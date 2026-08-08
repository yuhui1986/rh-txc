//! 单连接管理与连接注册表(M5 详细设计 §10.2)。
//!
//! §10.2 签名偏差(记录于任务执行记录):handle_connection 在
//! `(stream, state, chunk_cache, connection_id)` 之外增加 registry
//! (注册/注销 + 下行通道)与 config(max_players 等运行参数)。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, RwLock};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use super::protocol::{
    decode_client_message, encode_server_message, handle_message, parse_frames, ClientMessage,
    ServerMessage,
};
use crate::config::ServerConfig;
use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;

/// 基于 TCP 的 WebSocket 流(服务端 accept 侧;一期不做 TLS)。
pub type TcpWebSocketStream = WebSocketStream<TcpStream>;

/// 连接注册表:connection_id → 下行消息通道。
///
/// - 连接建立时注册、关闭时注销(handle_connection);
/// - Tick 处理器 / AOI 通过 Player.connection_id 找到下行通道,
///   推送 MoveResult / ChunkUpdate / ChunkData+EntityData(§10.4)。
#[derive(Default)]
pub struct ConnectionRegistry {
    conns: Mutex<HashMap<u64, mpsc::UnboundedSender<ServerMessage>>>,
    next_id: AtomicU64,
}

impl ConnectionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 分配全局唯一连接 id。
    pub fn next_connection_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// 注册连接的下行通道。
    pub fn register(&self, id: u64, tx: mpsc::UnboundedSender<ServerMessage>) {
        self.lock_conns().insert(id, tx);
    }

    /// 注销连接(断线时调用)。
    pub fn unregister(&self, id: u64) {
        self.lock_conns().remove(&id);
    }

    /// 向指定连接推送下行消息;连接不存在时返回 false(调用方记日志)。
    pub fn send_to(&self, id: u64, msg: ServerMessage) -> bool {
        let tx = self.lock_conns().get(&id).cloned();
        match tx {
            Some(tx) => tx.send(msg).is_ok(),
            None => false,
        }
    }

    /// 广播下行消息给全部在线连接,返回成功发送数(M7:领地扩张广播)。
    pub fn broadcast(&self, msg: &ServerMessage) -> usize {
        let conns = self.lock_conns();
        let mut sent = 0usize;
        for tx in conns.values() {
            if tx.send(msg.clone()).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    /// 当前在线连接数。
    pub fn len(&self) -> usize {
        self.lock_conns().len()
    }

    /// 是否无在线连接。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 中毒锁恢复:注册表在 panic 路径上允许丢失,但服务不得崩溃。
    fn lock_conns(&self) -> MutexGuard<'_, HashMap<u64, mpsc::UnboundedSender<ServerMessage>>> {
        self.conns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// 单连接生命周期(§10.2):
/// 1. 注册连接到 registry;
/// 2. 收二进制帧 → 缓冲 → 按 §5.1 帧格式解析 → handle_message,
///    即时响应(MapInfo/ChunkData/EntityData/Pong)经下行通道发送;
/// 3. 下行通道消息(即时响应 + Tick/AOI 推送)编码为帧发出;
/// 4. 关闭:注销连接,清除该连接绑定的玩家 connection_id
///    (保留玩家与占地数据,允许重连)。
///
/// 单任务读写:一期连接数少,慢发送只阻塞当前连接,简化实现。
pub async fn handle_connection(
    stream: TcpWebSocketStream,
    state: Arc<RwLock<GameState>>,
    chunk_cache: Arc<ChunkCache>,
    registry: Arc<ConnectionRegistry>,
    config: ServerConfig,
    connection_id: u64,
) {
    let (mut sink, mut ws_stream) = stream.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();
    registry.register(connection_id, tx.clone()); // 注册表持一份;本任务留一份发即时响应
    let mut buf: Vec<u8> = Vec::new();

    loop {
        tokio::select! {
            incoming = ws_stream.next() => {
                let Some(result) = incoming else { break };
                match result {
                    Ok(Message::Binary(data)) => {
                        buf.extend_from_slice(&data);
                        let (frames, consumed) = parse_frames(&buf);
                        let mut reject_full = false;
                        for (msg_type, payload) in frames {
                            match decode_client_message(msg_type, payload) {
                                Ok(msg) => {
                                    // 容量检查(§4 max_players):满员时拒绝新玩家。
                                    if let ClientMessage::Connect { player_id } = &msg {
                                        let s = state.read().await;
                                        if !s.players.contains_key(player_id)
                                            && s.players.len() >= config.max_players as usize
                                        {
                                            reject_full = true;
                                            break;
                                        }
                                    }
                                    for resp in
                                        handle_message(msg, &state, &chunk_cache, connection_id).await
                                    {
                                        let _ = tx.send(resp);
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("conn {connection_id}: {e}");
                                }
                            }
                        }
                        buf.drain(..consumed);
                        if reject_full {
                            tracing::warn!(
                                "server full (max_players={}), closing conn {connection_id}",
                                config.max_players
                            );
                            break;
                        }
                    }
                    Ok(Message::Ping(data)) => {
                        // WS 层心跳(区别于应用层 0xFE Ping):按 RFC 回 Pong。
                        if sink.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Ok(Message::Close(_)) => break,
                    Ok(_) => {} // Text / Pong:协议为纯二进制,忽略
                    Err(e) => {
                        tracing::debug!("conn {connection_id} read error: {e}");
                        break;
                    }
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(msg) => match encode_server_message(&msg) {
                        Ok(bytes) => {
                            if sink.send(Message::Binary(bytes)).await.is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::error!("conn {connection_id}: encode failed: {e}");
                        }
                    },
                    None => break,
                }
            }
        }
    }

    registry.unregister(connection_id);
    let mut s = state.write().await;
    for player in s.players.values_mut() {
        if player.connection_id == Some(connection_id) {
            player.connection_id = None;
        }
    }
    drop(s);
    tracing::info!("conn {connection_id} closed");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 注册表:注册/推送/注销语义。
    #[tokio::test]
    async fn registry_send_and_unregister() {
        let registry = ConnectionRegistry::new();
        let id = registry.next_connection_id();
        assert_eq!(registry.len(), 0);
        assert!(registry.is_empty());

        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(id, tx);
        assert_eq!(registry.len(), 1);

        let msg = ServerMessage::Pong { timestamp: 1 };
        assert!(registry.send_to(id, msg.clone()));
        assert_eq!(rx.recv().await, Some(msg));

        // 未知连接:返回 false。
        assert!(!registry.send_to(999, ServerMessage::Pong { timestamp: 2 }));

        registry.unregister(id);
        assert!(registry.is_empty());
        assert!(!registry.send_to(id, ServerMessage::Pong { timestamp: 3 }));
    }

    /// 连接 id 单调递增且唯一。
    #[test]
    fn registry_ids_unique() {
        let registry = ConnectionRegistry::new();
        let a = registry.next_connection_id();
        let b = registry.next_connection_id();
        assert_ne!(a, b);
    }
}
