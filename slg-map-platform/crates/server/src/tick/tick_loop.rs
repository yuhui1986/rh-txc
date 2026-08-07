//! Tick 主循环(M5 详细设计 §7.1)。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, RwLock};

use crate::config::ServerConfig;
use crate::network::connection::ConnectionRegistry;
use crate::persistence::snapshot::create_snapshot;
use crate::persistence::sqlite::{lock_db, DbPool};
use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;
use crate::tick::tick_handlers::process_tick;

/// Tick 主循环。
/// 每秒执行 config.tick_rate_hz 次。
/// 禁令 5:单次 tick 处理超过 tick 间隔时日志告警。
///
/// `net` 为连接注册表(可选):传入时命令结果(MoveResult/ChunkUpdate,
/// §10.4)在 tick 中推送给发起连接。
/// `db` 为持久化句柄(可选):传入时执行 §7.2 步骤 3 "快照检查"
/// (墙钟计时,间隔 config.snapshot_interval_secs;0 = 禁用周期快照)。
/// 与 §7.1 签名差异见任务执行记录。
pub async fn run_tick_loop(
    state: Arc<RwLock<GameState>>,
    chunk_cache: Arc<ChunkCache>,
    config: &ServerConfig,
    net: Option<Arc<ConnectionRegistry>>,
    db: Option<DbPool>,
    shutdown: broadcast::Sender<()>,
) {
    let tick_duration = Duration::from_secs_f64(1.0 / f64::from(config.tick_rate_hz));
    let mut interval = tokio::time::interval(tick_duration);
    let mut shutdown_rx = shutdown.subscribe();
    let snapshot_interval = Duration::from_secs(config.snapshot_interval_secs);
    let mut last_snapshot = tokio::time::Instant::now();

    loop {
        tokio::select! {
            _ = interval.tick() => {
                let start = std::time::Instant::now();
                process_tick(&state, &chunk_cache, config, net.as_deref(), db.as_ref()).await;
                let elapsed = start.elapsed();
                if elapsed > tick_duration {
                    tracing::warn!(
                        elapsed_ms = elapsed.as_millis() as u64,
                        interval_ms = tick_duration.as_millis() as u64,
                        "tick processing exceeded tick interval"
                    );
                }
                // §7.2 步骤 3:快照检查(墙钟间隔;0 = 禁用)。
                if config.snapshot_interval_secs > 0
                    && last_snapshot.elapsed() >= snapshot_interval
                {
                    if let Some(db) = &db {
                        last_snapshot = tokio::time::Instant::now();
                        let s = state.read().await;
                        let conn = lock_db(db);
                        match create_snapshot(&conn, &s) {
                            Ok(()) => tracing::info!(tick = s.tick, "periodic snapshot saved"),
                            Err(e) => tracing::warn!("periodic snapshot failed: {e}"),
                        }
                    }
                }
            }
            _ = shutdown_rx.recv() => {
                tracing::info!("tick loop shutting down");
                break;
            }
        }
    }
}
