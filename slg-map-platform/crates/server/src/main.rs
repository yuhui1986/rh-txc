//! SLG 游戏服务端入口(M5 详细设计 §14-T0/T3/T4)。
//!
//! 启动流程:配置解析 → 地图加载 → 数据库打开 + 快照恢复 →
//! 运行时 seeding(势力/实体) → Tick 循环 → WebSocket 监听;
//! Ctrl+C 触发 shutdown 广播与最终快照。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, RwLock};

use server::config::{ServerConfig, USAGE};
use server::error::ServerError;
use server::network::connection::ConnectionRegistry;
use server::network::ws_server::start_ws_server;
use server::persistence::snapshot::{create_snapshot, restore_snapshot};
use server::persistence::sqlite::{lock_db, open_db, DbPool};
use server::state::chunk_cache::ChunkCache;
use server::state::game_state::GameState;
use server::tick::tick_loop::run_tick_loop;

/// shutdown 后等待后台任务退出的宽限时间。
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

fn main() -> Result<(), ServerError> {
    tracing_subscriber::fmt::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let config = ServerConfig::from_args(&args)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(run(config))
}

async fn run(config: ServerConfig) -> Result<(), ServerError> {
    tracing::info!(map_dir = %config.map_dir, "loading map");
    let cache = Arc::new(ChunkCache::load(&config.map_dir)?);
    let m = cache.manifest();
    // T0 验收输出格式(保持不变)。
    println!(
        "Map loaded: {}x{}, {} chunks, {} entities",
        m.width,
        m.height,
        cache.chunk_count(),
        cache.entities().len()
    );

    // 持久化(T4):打开数据库并尝试从最新快照恢复(DoD:启动时自动恢复)。
    let db = open_database(&config.db_path)?;
    let state = restore_or_fresh(&db, m.chunks_x, m.chunks_y)?;

    // M6/M7 修复(审查报告问题 #1/#2):从 ChunkCache seeding 运行时状态。
    // v2 快照已含 factions(不覆盖);v1 快照/全新状态从 factions.json 装载。
    // entities 不入快照,每次启动从 entities.json 装载(城池补默认属性)。
    {
        let mut s = state.write().await;
        s.seed_from_cache(&cache);
    }

    let registry = Arc::new(ConnectionRegistry::new());
    let (shutdown, _rx) = broadcast::channel::<()>(1);

    // Tick 循环(带连接注册表 + 持久化句柄):命令结果推送(§10.4、周期快照 §7.2)。
    let tick_handle = {
        let (s, c, cfg, net, d, sd) = (
            state.clone(),
            cache.clone(),
            config.clone(),
            registry.clone(),
            db.clone(),
            shutdown.clone(),
        );
        tokio::spawn(async move { run_tick_loop(s, c, &cfg, Some(net), Some(d), sd).await })
    };

    let addr = start_ws_server(&config, state.clone(), cache, registry, shutdown.clone()).await?;
    println!("WebSocket server listening on ws://{addr}");

    // 等待 Ctrl+C → 广播 shutdown。
    match tokio::signal::ctrl_c().await {
        Ok(()) => {
            tracing::info!("ctrl-c received, shutting down");
            let _ = shutdown.send(());
        }
        Err(e) => tracing::warn!("ctrl-c listener failed: {e}"),
    }
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, tick_handle).await;

    // 停机前最终快照(周期快照未触发时也保证占地状态可恢复,附录 A 步骤 6)。
    let s = state.read().await;
    let conn = lock_db(&db);
    match create_snapshot(&conn, &s) {
        Ok(()) => tracing::info!(tick = s.tick, "final snapshot saved"),
        Err(e) => tracing::warn!("final snapshot failed: {e}"),
    }
    Ok(())
}

/// 打开数据库并确保父目录存在。
///
/// 目录创建放在此处而非 open_db:PersistenceError 变体由 §6.4 锁定,
/// 无 Io 变体,io 错误在此经 ServerError::Io 上报。
fn open_database(path: &str) -> Result<DbPool, ServerError> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(open_db(path)?)
}

/// 从最新快照恢复;无快照或地图维度不匹配时返回全新状态。
///
/// 维度校验:快照内 chunks_x/chunks_y 与当前 manifest 不一致说明
/// 地图已更换,旧占地数据无意义,弃用快照(记警告)。
fn restore_or_fresh(
    db: &DbPool,
    chunks_x: u16,
    chunks_y: u16,
) -> Result<Arc<RwLock<GameState>>, ServerError> {
    let restored = {
        let conn = lock_db(db);
        restore_snapshot(&conn)?
    };
    match restored {
        Some(s) if s.occupations.chunks_x() == chunks_x && s.occupations.chunks_y() == chunks_y => {
            tracing::info!(
                tick = s.tick,
                players = s.players.len(),
                occupied = s.occupations.occupied_count(),
                factions = s.factions.len(),
                "restored state from snapshot"
            );
            Ok(Arc::new(RwLock::new(s)))
        }
        Some(s) => {
            tracing::warn!(
                snapshot_chunks_x = s.occupations.chunks_x(),
                snapshot_chunks_y = s.occupations.chunks_y(),
                map_chunks_x = chunks_x,
                map_chunks_y = chunks_y,
                "snapshot map dimensions mismatch, starting fresh"
            );
            Ok(Arc::new(RwLock::new(GameState::new(chunks_x, chunks_y))))
        }
        None => Ok(Arc::new(RwLock::new(GameState::new(chunks_x, chunks_y)))),
    }
}
