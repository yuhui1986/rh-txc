//! Tauri command 数据类型与模块声明(M1 §4.1)。

pub mod entities;
pub mod faction;
pub mod m12_analysis;
pub mod map_gen;
pub mod map_io;
pub mod sandbox;
pub mod victory;
pub mod workshop;

/// 传递给前端的 chunk 数据(不含二进制 header)。
#[derive(serde::Serialize)]
pub struct ChunkData {
    pub cx: u16,
    pub cy: u16,
    /// 7 个 tile 数组,顺序 terrain/feature/level/resource/region/elevation/flags;
    /// region 序列化为 u16 LE 字节流(8192 bytes = 4096 × u16)。
    pub terrain: Vec<u8>,
    pub feature: Vec<u8>,
    pub level: Vec<u8>,
    pub resource: Vec<u8>,
    pub region: Vec<u8>,
    pub elevation: Vec<u8>,
    pub flags: Vec<u8>,
}

impl ChunkData {
    /// 从 map-core Chunk 转换;region 展开为 u16 LE 字节流。
    pub fn from_chunk(chunk: &map_core::Chunk) -> Self {
        let mut region = Vec::with_capacity(chunk.region.len() * 2);
        for &v in &chunk.region {
            region.extend_from_slice(&v.to_le_bytes());
        }
        ChunkData {
            cx: chunk.coord.cx,
            cy: chunk.coord.cy,
            terrain: chunk.terrain.to_vec(),
            feature: chunk.feature.to_vec(),
            level: chunk.level.to_vec(),
            resource: chunk.resource.to_vec(),
            region,
            elevation: chunk.elevation.to_vec(),
            flags: chunk.flags.to_vec(),
        }
    }
}

/// 地图元信息。
#[derive(serde::Serialize)]
pub struct MapInfo {
    /// tile 数。
    pub width: u16,
    /// tile 数。
    pub height: u16,
    /// chunk 列数。
    pub chunks_x: u16,
    /// chunk 行数。
    pub chunks_y: u16,
    pub chunk_count: usize,
}
// ---------------------------------------------------------------------------
// 相对路径解析(M1 人工验证修复):Tauri dev 启动进程的 cwd 不一定是 apps/editor,
// 前端传来的相对地图路径(如 ../../target/test-map.pkg)不能只按 cwd 解析。
// 依次尝试基准目录:1) 当前工作目录;2) 可执行文件目录的上级(target/debug|release
// → target);3) 再上一级(仓库根);4) apps/editor(CARGO_MANIFEST_DIR 的上级,
// 文档相对路径的书写基准);5) 编译期 CARGO_MANIFEST_DIR(兜底)。
// 读取型解析还额外容忍多余的 ../(去掉开头 .. 段后重试)。
// ---------------------------------------------------------------------------

fn base_candidates() -> Vec<std::path::PathBuf> {
    let mut bases = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            if let Some(target_dir) = exe_dir.parent() {
                bases.push(target_dir.to_path_buf());
                if let Some(root_dir) = target_dir.parent() {
                    bases.push(root_dir.to_path_buf());
                }
            }
        }
    }
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // apps/editor(CARGO_MANIFEST_DIR 的上级):文档里的相对路径
    // (如 ../../target/test-map.pkg)就是以它为基准写的。
    if let Some(editor_dir) = manifest_dir.parent() {
        bases.push(editor_dir.to_path_buf());
    }
    bases.push(manifest_dir);
    bases
}

/// 解析读取型地图包路径:绝对路径原样返回;相对路径依次尝试基准目录,
/// 返回目录下存在 probe 文件(如 manifest.json / config.json)的第一个。
pub(crate) fn resolve_existing_dir(dir: &str, probe: &str) -> Result<std::path::PathBuf, String> {
    let raw = std::path::Path::new(dir);
    if raw.is_absolute() {
        return Ok(raw.to_path_buf());
    }
    let mut tried = Vec::new();
    for base in base_candidates() {
        let cand = base.join(raw);
        if cand.join(probe).is_file() {
            return Ok(cand);
        }
        tried.push(cand.display().to_string());
    }
    // 兜底:去掉相对路径开头的 `..` 段后再按各基准尝试(容忍多余的 ../)。
    let stripped = strip_leading_parent(raw);
    if stripped != raw {
        for base in base_candidates() {
            let cand = base.join(stripped);
            if cand.join(probe).is_file() {
                return Ok(cand);
            }
            tried.push(cand.display().to_string());
        }
    }
    Err(format!(
        "未找到地图包 {dir}(相对路径依次尝试基准目录,均无 {probe}):{}",
        tried.join(" | ")
    ))
}

/// 地图包目录双探测解析(M6 修复 P1-7):M3 布局 map.pkg 以 config.json 为标志,
/// M1 demo 布局以 manifest.json 为标志。先试 config.json,再试 manifest.json。
pub(crate) fn resolve_map_dir(dir: &str) -> Result<std::path::PathBuf, String> {
    resolve_existing_dir(dir, "config.json").or_else(|_| resolve_existing_dir(dir, "manifest.json"))
}

/// 去掉相对路径开头的全部 `..` 组件(容忍多余的 ../)。
fn strip_leading_parent(mut path: &std::path::Path) -> &std::path::Path {
    while let Ok(rest) = path.strip_prefix("..") {
        path = rest;
    }
    path
}

/// 解析写入型输出路径:绝对路径直接使用;相对路径优先复用各基准下已存在的
/// 候选目录(覆盖场景),其次取父目录已存在的候选(创建场景,保证落在
/// 工作区已知位置如 target/),否则回退第一个存在的基准目录。
/// 均确保目录已创建(create_dir_all)。
pub(crate) fn resolve_output_dir(dir: &str) -> Result<std::path::PathBuf, String> {
    let raw = std::path::Path::new(dir);
    if raw.is_absolute() {
        std::fs::create_dir_all(raw)
            .map_err(|e| format!("创建输出目录 {} 失败: {e}", raw.display()))?;
        return Ok(raw.to_path_buf());
    }
    let bases = base_candidates();
    let cand = match pick_output_candidate(raw, &bases) {
        Some(c) => c,
        None => {
            let base = bases
                .iter()
                .find(|b| b.is_dir())
                .ok_or_else(|| "无可用基准目录,无法解析相对输出路径".to_string())?;
            base.join(raw)
        }
    };
    std::fs::create_dir_all(&cand)
        .map_err(|e| format!("创建输出目录 {} 失败: {e}", cand.display()))?;
    Ok(cand)
}

/// 挑选写入型候选目录:优先返回已存在的候选(覆盖场景);其次返回
/// 第一个父目录已存在的候选(创建后落在已知目录下);否则 None。
fn pick_output_candidate(
    raw: &std::path::Path,
    bases: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    let cands: Vec<std::path::PathBuf> = bases.iter().map(|b| b.join(raw)).collect();
    if let Some(existing) = cands.iter().find(|c| c.is_dir()).cloned() {
        return Some(existing);
    }
    cands
        .into_iter()
        .find(|c| c.parent().is_some_and(|p| p.is_dir()))
}

#[cfg(test)]
mod tests {
    use super::{pick_output_candidate, strip_leading_parent};
    use std::path::Path;

    #[test]
    fn strip_leading_parent_removes_all_dotdot() {
        assert_eq!(
            strip_leading_parent(Path::new("../../target/test-map.pkg")),
            Path::new("target/test-map.pkg")
        );
        assert_eq!(
            strip_leading_parent(Path::new("target/test-map.pkg")),
            Path::new("target/test-map.pkg")
        );
        assert_eq!(
            strip_leading_parent(Path::new("../../../a/b")),
            Path::new("a/b")
        );
    }

    #[test]
    fn pick_output_candidate_prefers_existing_then_known_parent() {
        let root = std::env::temp_dir().join("editor_resolve_output_test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("x")).unwrap();
        std::fs::create_dir_all(root.join("a")).unwrap();
        let bases = vec![root.join("a"), root.clone()];
        // x 在 root 下已存在 → 复用已有目录(a 排前但 a/x 不存在)。
        assert_eq!(
            pick_output_candidate(Path::new("x"), &bases).unwrap(),
            root.join("x")
        );
        // x/sub:a/x/sub 父目录不存在;root/x/sub 父目录 root/x 存在 → 后者。
        assert_eq!(
            pick_output_candidate(Path::new("x/sub"), &bases).unwrap(),
            root.join("x/sub")
        );
        // y/z:两个候选的父目录都不存在 → None(交给调用方回退)。
        assert!(pick_output_candidate(Path::new("y/z"), &bases).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
