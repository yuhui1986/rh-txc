//! 文件读写 + 文件名约定(docs/M0-详细设计.md §6)。

use std::fs;
use std::path::Path;

use crate::chunk::{Chunk, ChunkCoord};
use crate::codec;
use crate::error::FormatError;

/// 写文件:encode 后普通写入;IO 错误映射 `FormatError::Io`。
pub fn write_chunk(path: &Path, chunk: &Chunk) -> Result<(), FormatError> {
    let bytes = codec::encode(chunk)?;
    fs::write(path, bytes)?;
    Ok(())
}

/// 读文件 + decode。文件不存在 -> `FormatError::Io`。
pub fn read_chunk(path: &Path) -> Result<Box<Chunk>, FormatError> {
    let bytes = fs::read(path)?;
    codec::decode(&bytes)
}

/// 文件名约定:"c_0032_0017.bin"(cx/cy 4 位十进制补零)。
pub fn chunk_file_name(coord: ChunkCoord) -> String {
    format!("c_{:04}_{:04}.bin", coord.cx, coord.cy)
}

/// 文件名解析;不合法 -> `FormatError::BadFileName`。
///
/// 接受形如 "c_0032_0017.bin" 或 "c_0032_0017"(后缀可有可无);
/// 纯字符串解析,不依赖文件系统,禁止 panic。
pub fn parse_chunk_file_name(name: &str) -> Result<ChunkCoord, FormatError> {
    let bad = || FormatError::BadFileName(name.to_string());
    let stem = name.strip_suffix(".bin").unwrap_or(name);
    let rest = stem.strip_prefix("c_").ok_or_else(bad)?;
    let (cx_str, cy_str) = rest.split_once('_').ok_or_else(bad)?;
    let cx = parse_coord_part(cx_str).ok_or_else(bad)?;
    let cy = parse_coord_part(cy_str).ok_or_else(bad)?;
    Ok(ChunkCoord { cx, cy })
}

/// 解析单个坐标分量:非空纯十进制数字,值域不超过 u16。
fn parse_coord_part(s: &str) -> Option<u16> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u16>().ok()
}
