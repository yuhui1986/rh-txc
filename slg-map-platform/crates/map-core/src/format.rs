//! 格式常量与偏移(docs/M0-详细设计.md §5)。
//!
//! 本节全部为锁定规格:常量值、偏移、顺序不得修改。

/// 文件魔数,原始字节比较,不按整数解析。
pub const MAGIC: [u8; 4] = *b"MAPC";
/// 当前格式版本。
pub const FORMAT_VERSION: u16 = 1;
/// header 字节数。
pub const HEADER_SIZE: usize = 16;
/// 未压缩 payload 字节数(7 个数组段合计)。
pub const PAYLOAD_SIZE: usize = 32_768;
/// zstd 压缩级别(常量,保证编码确定性)。
pub const ZSTD_LEVEL: i32 = 3;

// ---- header 偏移(§5.2) ----
pub const OFF_MAGIC: usize = 0;
pub const OFF_VERSION: usize = 4;
pub const OFF_CX: usize = 6;
pub const OFF_CY: usize = 8;
pub const OFF_CRC32: usize = 10;
pub const OFF_RESERVED: usize = 14;

// ---- payload 偏移(§5.3) ----
pub const OFF_P_TERRAIN: usize = 0;
pub const OFF_P_FEATURE: usize = 4096;
pub const OFF_P_LEVEL: usize = 8192;
pub const OFF_P_RESOURCE: usize = 12288;
pub const OFF_P_REGION: usize = 16384;
pub const OFF_P_ELEVATION: usize = 24576;
pub const OFF_P_FLAGS: usize = 28672;
