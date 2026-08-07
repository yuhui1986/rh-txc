//! 内存字节 编/解码(docs/M0-详细设计.md §5、§6)。
//!
//! 字节布局、端序、校验顺序为锁定规格,不得调整。

use crate::chunk::{Chunk, ChunkCoord, TILES_PER_CHUNK};
use crate::error::FormatError;
use crate::format;

/// Chunk -> 完整文件字节(header + zstd frame)。
///
/// 唯一错误来源:zstd 压缩失败(复用 `Decompress` 变体,reason 注明 encode)。
pub fn encode(chunk: &Chunk) -> Result<Vec<u8>, FormatError> {
    let mut payload = Vec::with_capacity(format::PAYLOAD_SIZE);
    payload.extend_from_slice(&chunk.terrain);
    payload.extend_from_slice(&chunk.feature);
    payload.extend_from_slice(&chunk.level);
    payload.extend_from_slice(&chunk.resource);
    for &v in chunk.region.iter() {
        payload.extend_from_slice(&v.to_le_bytes());
    }
    payload.extend_from_slice(&chunk.elevation);
    payload.extend_from_slice(&chunk.flags);
    debug_assert_eq!(payload.len(), format::PAYLOAD_SIZE);

    let crc = crc32fast::hash(&payload);
    let compressed = zstd::stream::encode_all(&payload[..], format::ZSTD_LEVEL).map_err(|e| {
        FormatError::Decompress {
            reason: format!("zstd encode failed: {e}"),
        }
    })?;

    let mut out = Vec::with_capacity(format::HEADER_SIZE + compressed.len());
    out.extend_from_slice(&format::MAGIC);
    out.extend_from_slice(&format::FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&chunk.coord.cx.to_le_bytes());
    out.extend_from_slice(&chunk.coord.cy.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved,恒 0
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// 完整文件字节 -> Chunk。按 §5.5 顺序校验;任何畸形输入返回 Err,禁止 panic。
pub fn decode(bytes: &[u8]) -> Result<Box<Chunk>, FormatError> {
    // 1. 总长 >= 16
    if bytes.len() < format::HEADER_SIZE {
        return Err(FormatError::TooShort {
            expected_min: format::HEADER_SIZE,
            actual: bytes.len(),
        });
    }
    // 2. magic
    let mut magic = [0u8; 4];
    magic.copy_from_slice(&bytes[format::OFF_MAGIC..format::OFF_MAGIC + 4]);
    if magic != format::MAGIC {
        return Err(FormatError::BadMagic { found: magic });
    }
    // 3. format_version
    let version = read_u16_le(bytes, format::OFF_VERSION);
    if version != format::FORMAT_VERSION {
        return Err(FormatError::UnsupportedVersion {
            found: version,
            supported: format::FORMAT_VERSION,
        });
    }
    let cx = read_u16_le(bytes, format::OFF_CX);
    let cy = read_u16_le(bytes, format::OFF_CY);
    let header_crc = read_u32_le(bytes, format::OFF_CRC32);
    // reserved(§5.2):读取忽略

    // 4. zstd 解压 [16..]
    let payload = zstd::stream::decode_all(&bytes[format::HEADER_SIZE..]).map_err(|e| {
        FormatError::Decompress {
            reason: e.to_string(),
        }
    })?;
    // 5. 解压结果长度 == 32768
    if payload.len() != format::PAYLOAD_SIZE {
        return Err(FormatError::PayloadSize {
            expected: format::PAYLOAD_SIZE,
            actual: payload.len(),
        });
    }
    // 6. crc32(未压缩 payload) == header crc32
    let actual_crc = crc32fast::hash(&payload);
    if actual_crc != header_crc {
        return Err(FormatError::CrcMismatch {
            expected: header_crc,
            actual: actual_crc,
        });
    }
    // 7. 按 §5.3 切分数组,组装 Chunk(Box 构造,避免栈上大数组按值传递)
    let mut chunk = Chunk::new(ChunkCoord { cx, cy });
    chunk
        .terrain
        .copy_from_slice(segment(&payload, format::OFF_P_TERRAIN));
    chunk
        .feature
        .copy_from_slice(segment(&payload, format::OFF_P_FEATURE));
    chunk
        .level
        .copy_from_slice(segment(&payload, format::OFF_P_LEVEL));
    chunk
        .resource
        .copy_from_slice(segment(&payload, format::OFF_P_RESOURCE));
    let region_bytes =
        &payload[format::OFF_P_REGION..format::OFF_P_REGION + TILES_PER_CHUNK * size_of::<u16>()];
    for (slot, pair) in chunk.region.iter_mut().zip(region_bytes.chunks_exact(2)) {
        *slot = u16::from_le_bytes([pair[0], pair[1]]);
    }
    chunk
        .elevation
        .copy_from_slice(segment(&payload, format::OFF_P_ELEVATION));
    chunk
        .flags
        .copy_from_slice(segment(&payload, format::OFF_P_FLAGS));
    Ok(chunk)
}

/// payload 中某 u8 数组段(长 4096)的切片。调用方已保证 payload 长度合法。
fn segment(payload: &[u8], off: usize) -> &[u8] {
    &payload[off..off + TILES_PER_CHUNK]
}

/// 从字节序列指定偏移读 u16 LE。调用方已保证越界安全(header 长度已校验)。
fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

/// 从字节序列指定偏移读 u32 LE。调用方已保证越界安全(header 长度已校验)。
fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}
