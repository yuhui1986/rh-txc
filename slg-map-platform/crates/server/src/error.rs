//! 服务端错误类型(M5 详细设计 §6.4)。

use thiserror::Error;

/// 服务端全局错误类型。
/// 被 ChunkCache::load(§5)、start_ws_server(§10)等函数签名引用。
#[derive(Debug, Error)]
pub enum ServerError {
    #[error("map load error: {0}")]
    MapLoadError(String),

    #[error("chunk not found: ({cx}, {cy})")]
    ChunkNotFound { cx: u16, cy: u16 },

    #[error("protocol error: {0}")]
    ProtocolError(String),

    #[error("persistence error: {0}")]
    PersistenceError(#[from] PersistenceError),

    #[error("tick timeout: processing exceeded tick interval ({elapsed_ms}ms)")]
    TickTimeout { elapsed_ms: u64 },

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// 持久化子系统错误类型(§11 引用)。
#[derive(Debug, Error)]
pub enum PersistenceError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("snapshot not found")]
    SnapshotNotFound,

    #[error("snapshot corrupted: {0}")]
    SnapshotCorrupted(String),

    #[error("serialization error: {0}")]
    SerializationError(String),
}
