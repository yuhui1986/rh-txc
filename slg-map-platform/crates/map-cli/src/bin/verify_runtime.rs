//! T6 独立验收程序:加载 runtime/ 导出产物并验证数据正确性。
//!
//! 用法:`cargo run -p map-cli --bin verify_runtime -- [runtime目录]`,
//! 目录缺省为 `target/runtime`。任何一步不符合预期即以非零码退出。
//!
//! 验证内容(docs/M3-详细设计.md 附录 A 第 4/5 步的自动化版本):
//! 1. manifest.json 可解析、format_version=1、chunks 数组与网格一致;
//! 2. 每个 manifest 条目对应的 chunk 文件可解码,文件头坐标与清单一致,网格全覆盖;
//! 3. chunks/ 目录无清单之外的多余 .bin;
//! 4. entities.json / regions.json 可解析为强类型;
//! 5. minimap.png 存在且带 PNG 魔数。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use map_core::entity::{EntitiesFile, RegionsFile};
use map_core::export::manifest::Manifest;
use map_core::read_chunk;

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn main() -> ExitCode {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/runtime".to_string());
    match verify(Path::new(&dir)) {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("FAIL: {msg}");
            ExitCode::FAILURE
        }
    }
}

/// 全量验证;任一步失败返回错误描述,不 panic。
fn verify(dir: &Path) -> Result<String, String> {
    // 1. manifest.json
    let manifest_text = read_text(&dir.join("manifest.json"))?;
    let manifest: Manifest =
        serde_json::from_str(&manifest_text).map_err(|e| format!("manifest.json 解析失败: {e}"))?;
    if manifest.format_version != 1 {
        return Err(format!(
            "format_version 期望 1,实际 {}",
            manifest.format_version
        ));
    }
    let expected = usize::from(manifest.chunks_x) * usize::from(manifest.chunks_y);
    if manifest.chunks.len() != expected {
        return Err(format!(
            "manifest.chunks 共 {} 条,期望 {}",
            manifest.chunks.len(),
            expected
        ));
    }

    // 2. 逐 chunk 加载验证
    let mut seen = vec![false; expected];
    for mc in &manifest.chunks {
        if mc.cx >= manifest.chunks_x || mc.cy >= manifest.chunks_y {
            return Err(format!("chunk ({}, {}) 坐标越界", mc.cx, mc.cy));
        }
        let idx = usize::from(mc.cy) * usize::from(manifest.chunks_x) + usize::from(mc.cx);
        if seen[idx] {
            return Err(format!("chunk ({}, {}) 在清单中重复", mc.cx, mc.cy));
        }
        seen[idx] = true;
        let path = dir.join("chunks").join(&mc.file);
        let chunk = read_chunk(&path).map_err(|e| format!("读取 chunk {} 失败: {e}", mc.file))?;
        if chunk.coord.cx != mc.cx || chunk.coord.cy != mc.cy {
            return Err(format!(
                "chunk {} 文件头坐标 ({}, {}) 与清单 ({}, {}) 不符",
                mc.file, chunk.coord.cx, chunk.coord.cy, mc.cx, mc.cy
            ));
        }
    }
    if !seen.iter().all(|&s| s) {
        return Err("网格存在未覆盖的位置".to_string());
    }

    // 3. chunks/ 目录不得有多余文件
    let chunks_dir = dir.join("chunks");
    let mut on_disk = BTreeSet::new();
    let entries = fs::read_dir(&chunks_dir).map_err(|e| format!("读取 chunks/ 目录失败: {e}"))?;
    for entry in entries {
        let name = entry
            .map_err(|e| format!("目录项读取失败: {e}"))?
            .file_name()
            .to_string_lossy()
            .into_owned();
        if name.ends_with(".bin") {
            on_disk.insert(name);
        }
    }
    if on_disk.len() != manifest.chunks.len() {
        return Err(format!(
            "chunks/ 有 {} 个 .bin 文件,清单声明 {}",
            on_disk.len(),
            manifest.chunks.len()
        ));
    }

    // 4. entities.json / regions.json
    let entities: EntitiesFile = serde_json::from_str(&read_text(&dir.join("entities.json"))?)
        .map_err(|e| format!("entities.json 解析失败: {e}"))?;
    let regions: RegionsFile = serde_json::from_str(&read_text(&dir.join("regions.json"))?)
        .map_err(|e| format!("regions.json 解析失败: {e}"))?;

    // 5. minimap.png
    let png =
        fs::read(dir.join("minimap.png")).map_err(|e| format!("读取 minimap.png 失败: {e}"))?;
    if png.len() < PNG_MAGIC.len() || png[..PNG_MAGIC.len()] != PNG_MAGIC {
        return Err("minimap.png 缺少 PNG 魔数".to_string());
    }

    Ok(format!(
        "runtime 验证通过: {}x{} ({} chunks, chunk_size={}), {} entities, {} regions, minimap {}B, seed={}",
        manifest.width,
        manifest.height,
        manifest.chunks.len(),
        manifest.chunk_size,
        entities.entities.len(),
        regions.regions.len(),
        png.len(),
        manifest.generator_seed
    ))
}

/// 读文本文件,统一错误描述。
fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))
}
