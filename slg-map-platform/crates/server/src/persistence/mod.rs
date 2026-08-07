//! 持久化子系统(M5 详细设计 §11)。
//!
//! SQLite 只做快照与事件日志(禁令 4):运行时数据全量内存驻留(禁令 3),
//! 数据库不作为运行时数据源。

pub mod event_log;
pub mod snapshot;
pub mod sqlite;
