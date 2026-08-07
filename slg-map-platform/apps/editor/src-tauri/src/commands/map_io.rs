//! map.pkg 读取 commands(M1 §4.2)。
//!
//! map.pkg 目录结构:manifest.json + chunks 文件(c_%04d_%04d.bin,
//! map-core 二进制格式)。M1 的 manifest.json 为最小版本(§4.3)。

use std::path::Path;

use serde::Deserialize;

use super::{ChunkData, MapInfo};

/// manifest.json 中的单个 chunk 条目。
#[derive(Deserialize)]
struct ManifestChunk {
    cx: u16,
    cy: u16,
    file: String,
}

/// M1 最小版本 manifest.json(§4.3)。
#[derive(Deserialize)]
struct Manifest {
    format_version: u32,
    width: u16,
    height: u16,
    chunk_size: u16,
    chunks: Vec<ManifestChunk>,
}

/// load_map_pkg 的返回结构。
#[derive(serde::Serialize)]
pub struct MapPkgResult {
    pub info: MapInfo,
    pub chunks: Vec<ChunkData>,
}

fn read_manifest(map_dir: &str) -> Result<Manifest, String> {
    let path = Path::new(map_dir).join("manifest.json");
    let bytes = std::fs::read(&path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| format!("解析 manifest.json 失败: {e}"))?;
    if manifest.format_version != 1 {
        return Err(format!(
            "manifest.json format_version 应为 1,实际 {}",
            manifest.format_version
        ));
    }
    if manifest.chunk_size != map_core::CHUNK_SIZE {
        return Err(format!(
            "manifest.json chunk_size 应为 {},实际 {}",
            map_core::CHUNK_SIZE,
            manifest.chunk_size
        ));
    }
    if manifest.width == 0
        || manifest.height == 0
        || !manifest.width.is_multiple_of(manifest.chunk_size)
        || !manifest.height.is_multiple_of(manifest.chunk_size)
    {
        return Err(format!(
            "地图尺寸 {}x{} 必须为 chunk_size 的正整数倍",
            manifest.width, manifest.height
        ));
    }
    Ok(manifest)
}

/// 解析 chunk 文件的实际路径。M1 demo 布局把 chunk 文件放在包根目录,
/// M3 布局(generate/export 产物)放在 chunks/ 子目录,两者依次探测。
fn resolve_chunk_path(map_dir: &str, file: &str) -> Result<std::path::PathBuf, String> {
    let root = Path::new(map_dir);
    let candidates = [root.join(file), root.join("chunks").join(file)];
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format!("chunk 文件 {file} 不存在(已查根目录与 chunks/ 子目录)"))
}

/// 解码并校验单个 chunk 文件,坐标须与 manifest 条目一致。
fn load_entry(map_dir: &str, entry: &ManifestChunk) -> Result<ChunkData, String> {
    let path = resolve_chunk_path(map_dir, &entry.file)?;
    let chunk =
        map_core::read_chunk(&path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    if chunk.coord.cx != entry.cx || chunk.coord.cy != entry.cy {
        return Err(format!(
            "{}: header 坐标 ({},{}) 与 manifest 条目 ({},{}) 不一致",
            entry.file, chunk.coord.cx, chunk.coord.cy, entry.cx, entry.cy
        ));
    }
    Ok(ChunkData::from_chunk(&chunk))
}

/// 列出 map.pkg 下所有 chunk 坐标。
#[tauri::command]
pub fn list_chunks(map_dir: String) -> Result<Vec<(u16, u16)>, String> {
    let map_dir = super::resolve_existing_dir(&map_dir, "manifest.json")?
        .display()
        .to_string();
    let manifest = read_manifest(&map_dir)?;
    Ok(manifest.chunks.iter().map(|c| (c.cx, c.cy)).collect())
}

/// 加载单个 chunk,返回 7 个 tile 数组。
#[tauri::command]
pub fn load_chunk(map_dir: String, cx: u16, cy: u16) -> Result<ChunkData, String> {
    let map_dir = super::resolve_existing_dir(&map_dir, "manifest.json")?
        .display()
        .to_string();
    let manifest = read_manifest(&map_dir)?;
    let entry = manifest
        .chunks
        .iter()
        .find(|c| c.cx == cx && c.cy == cy)
        .ok_or_else(|| format!("manifest.json 中不存在 chunk ({cx}, {cy})"))?;
    load_entry(&map_dir, entry)
}

/// 加载整个 map.pkg,返回全部 chunk 数据。
#[tauri::command]
pub fn load_map_pkg(map_dir: String) -> Result<MapPkgResult, String> {
    let map_dir = super::resolve_existing_dir(&map_dir, "manifest.json")?
        .display()
        .to_string();
    let manifest = read_manifest(&map_dir)?;
    let chunks_x = manifest.width / manifest.chunk_size;
    let chunks_y = manifest.height / manifest.chunk_size;
    let expected = usize::from(chunks_x) * usize::from(chunks_y);
    if manifest.chunks.len() != expected {
        return Err(format!(
            "manifest.json chunk 数 {} 与网格 {chunks_x}x{chunks_y}={expected} 不一致",
            manifest.chunks.len()
        ));
    }
    let mut chunks = Vec::with_capacity(manifest.chunks.len());
    for entry in &manifest.chunks {
        chunks.push(load_entry(&map_dir, entry)?);
    }
    let info = MapInfo {
        width: manifest.width,
        height: manifest.height,
        chunks_x,
        chunks_y,
        chunk_count: chunks.len(),
    };
    Ok(MapPkgResult { info, chunks })
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_core::chunk::ChunkCoord;

    /// 在目录写一个 1x1 chunk 的最小 map.pkg;chunks_subdir=true 用 M3 布局。
    fn write_test_pkg(dir: &std::path::Path, chunks_subdir: bool) {
        let coord = ChunkCoord { cx: 0, cy: 0 };
        let file = map_core::chunk_file_name(coord);
        let chunk = map_core::Chunk::new(coord);
        let chunk_dir = if chunks_subdir {
            let d = dir.join("chunks");
            std::fs::create_dir_all(&d).expect("create chunks dir");
            d
        } else {
            dir.to_path_buf()
        };
        map_core::write_chunk(&chunk_dir.join(&file), &chunk).expect("write chunk");
        // 带 M3 额外字段(chunks_x/chunks_y/generated_at/generator_seed),
        // 验证编辑器 Manifest 结构对未知字段的容忍(serde 默认忽略)。
        let manifest = serde_json::json!({
            "format_version": 1,
            "width": 64,
            "height": 64,
            "chunk_size": 64,
            "chunks_x": 1,
            "chunks_y": 1,
            "chunks": [{ "cx": 0, "cy": 0, "file": file }],
            "generated_at": "2026-08-07T00:00:00Z",
            "generator_seed": 42,
        });
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).expect("write manifest");
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rh-m3-t6-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn load_map_pkg_reads_m1_root_layout() {
        let dir = temp_dir("m1");
        write_test_pkg(&dir, false);
        let result = load_map_pkg(dir.display().to_string()).expect("load root layout");
        assert_eq!(result.info.chunk_count, 1);
        assert_eq!(result.chunks.len(), 1);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn load_map_pkg_reads_m3_chunks_subdir_layout() {
        let dir = temp_dir("m3");
        write_test_pkg(&dir, true);
        let result = load_map_pkg(dir.display().to_string()).expect("load chunks/ layout");
        assert_eq!(result.info.chunk_count, 1);
        assert_eq!(result.chunks.len(), 1);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
