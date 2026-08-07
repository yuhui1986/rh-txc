//! 错误类型(见 M0 详细设计 §7)。

/// map-core 对外暴露的唯一错误类型。
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("file too short: need at least {expected_min} bytes, got {actual}")]
    TooShort { expected_min: usize, actual: usize },

    #[error("bad magic: expected MAPC, got {found:?}")]
    BadMagic { found: [u8; 4] },

    #[error("unsupported format_version {found} (this build supports {supported})")]
    UnsupportedVersion { found: u16, supported: u16 },

    #[error("zstd decompression failed: {reason}")]
    Decompress { reason: String },

    #[error("payload size mismatch: expected {expected}, got {actual}")]
    PayloadSize { expected: usize, actual: usize },

    #[error("crc32 mismatch: header {expected:#010x}, payload {actual:#010x}")]
    CrcMismatch { expected: u32, actual: u32 },

    #[error("bad chunk file name: {0}")]
    BadFileName(String),
}
