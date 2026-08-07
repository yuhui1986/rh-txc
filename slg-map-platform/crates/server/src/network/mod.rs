//! 网络层(M5 详细设计 §10)。
//!
//! - protocol:消息协议编解码与消息处理(§10.3/§10.4,与 M4 §5 一字不差);
//! - connection:单连接管理与连接注册表(§10.2);
//! - ws_server:WebSocket 监听与 accept 循环(§10.1)。

pub mod connection;
pub mod protocol;
pub mod ws_server;
