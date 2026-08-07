//! WebSocket 服务端(M5 详细设计 §10.1)。

use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::{broadcast, RwLock};

use super::connection::{handle_connection, ConnectionRegistry};
use crate::config::ServerConfig;
use crate::error::ServerError;
use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;

/// accept 失败后的退避间隔(避免错误风暴)。
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// 启动 WebSocket 服务端:绑定监听地址并派生 accept 循环(运行至 shutdown)。
/// 返回实际绑定地址(支持端口 0 的测试场景)。
///
/// 与 §10.1 签名差异(记录于任务执行记录):
/// - 增加 `registry` 参数:Tick 处理器经注册表向连接推送
///   MoveResult/ChunkUpdate(§10.4),注册表需在调用方与 Tick 循环共享;
/// - 返回 `SocketAddr` 而非 `()`:端口 0 时调用方需要实际地址。
pub async fn start_ws_server(
    config: &ServerConfig,
    state: Arc<RwLock<GameState>>,
    chunk_cache: Arc<ChunkCache>,
    registry: Arc<ConnectionRegistry>,
    shutdown: broadcast::Sender<()>,
) -> Result<std::net::SocketAddr, ServerError> {
    let listener = TcpListener::bind(&config.listen_addr).await?;
    let addr = listener.local_addr()?;
    tracing::info!(%addr, "WebSocket server listening");
    tokio::spawn(accept_loop(
        listener,
        state,
        chunk_cache,
        registry,
        config.clone(),
        shutdown,
    ));
    Ok(addr)
}

/// accept 循环:接收 TCP 连接 → WebSocket 握手 → 派生 handle_connection。
async fn accept_loop(
    listener: TcpListener,
    state: Arc<RwLock<GameState>>,
    chunk_cache: Arc<ChunkCache>,
    registry: Arc<ConnectionRegistry>,
    config: ServerConfig,
    shutdown: broadcast::Sender<()>,
) {
    let mut shutdown_rx = shutdown.subscribe();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok((tcp, peer)) => {
                        let connection_id = registry.next_connection_id();
                        match tokio_tungstenite::accept_async(tcp).await {
                            Ok(ws) => {
                                tracing::debug!(%peer, connection_id, "connection accepted");
                                tokio::spawn(handle_connection(
                                    ws,
                                    state.clone(),
                                    chunk_cache.clone(),
                                    registry.clone(),
                                    config.clone(),
                                    connection_id,
                                ));
                            }
                            Err(e) => {
                                tracing::warn!(%peer, "websocket handshake failed: {e}");
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("accept failed: {e}");
                        tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                    }
                }
            }
            _ = shutdown_rx.recv() => {
                tracing::info!("ws server shutting down");
                break;
            }
        }
    }
}
