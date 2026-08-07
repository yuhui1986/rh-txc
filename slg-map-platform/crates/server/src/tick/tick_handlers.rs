//! Tick 处理器(M5 详细设计 §7.2)。

use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::RwLock;

use map_core::CHUNK_SIZE;

use crate::aoi::chunk_aoi::ChunkAOI;
use crate::config::ServerConfig;
use crate::network::connection::ConnectionRegistry;
use crate::network::protocol::ServerMessage;
use crate::persistence::event_log::{log_event, GameEvent};
use crate::persistence::sqlite::{lock_db, DbPool};
use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::{GameCommand, GameState};
use crate::systems::movement::{process_move, MoveResult};
use crate::systems::occupation::{process_occupy, OccupyResult};

/// 单 tick 处理:tick += 1 → 消费命令队列 → 行军推进。
///
/// `net` 为连接注册表(可选):命令结果按 §10.4 推送给发起连接——
/// 占地成功 → ChunkUpdate;行军命令 → MoveResult。
/// `db` 为持久化句柄(可选):占地成功/行军到达事件写入事件日志(§11.3)。
/// AOI 更新(§7.2 步骤 2,T5):玩家进入新 chunk 时推送新增可见 chunk;
/// 快照检查(步骤 3)由 run_tick_loop 按墙钟计时(T4)。
pub async fn process_tick(
    state: &Arc<RwLock<GameState>>,
    chunk_cache: &Arc<ChunkCache>,
    config: &ServerConfig,
    net: Option<&ConnectionRegistry>,
    db: Option<&DbPool>,
) {
    let mut state = state.write().await;
    state.tick += 1;

    // 1. 处理待处理命令
    let commands = std::mem::take(&mut state.pending_commands);
    for cmd in commands {
        match cmd {
            GameCommand::Occupy { player_id, x, y } => {
                let result = process_occupy(&mut state, chunk_cache, player_id, x, y);
                if result == OccupyResult::Success {
                    push_chunk_update(&state, net, player_id, x, y);
                    log_event_if(db, state.tick, GameEvent::Occupy { player_id, x, y });
                }
            }
            GameCommand::Move {
                player_id,
                target_x,
                target_y,
            } => {
                let result = process_move(&mut state, chunk_cache, player_id, target_x, target_y);
                push_move_result(&state, net, player_id, result);
            }
        }
    }

    // 行军推进:每 tick 一步(§9);到达时记录 move 事件。
    advance_movements(&mut state, db);

    // 2. AOI 更新:进入新 chunk → 推送新增可见 chunk(§12,T5)。
    update_aoi(&mut state, chunk_cache, config, net);

    // 3. 快照检查:由 run_tick_loop 墙钟计时(T4)
}

/// 占地成功后向该玩家连接推送 ChunkUpdate(§10.4)。
/// tile_data = [(local_x: u8, local_y: u8, owner: u32 LE)](见 protocol 模块头)。
fn push_chunk_update(
    state: &GameState,
    net: Option<&ConnectionRegistry>,
    player_id: u32,
    x: u16,
    y: u16,
) {
    let Some(registry) = net else { return };
    let Some(conn) = connection_of_player(state, player_id) else {
        return;
    };
    let cx = x / CHUNK_SIZE;
    let cy = y / CHUNK_SIZE;
    let mut tile_data = Vec::with_capacity(6);
    tile_data.push((x % CHUNK_SIZE) as u8); // chunk 内局部坐标 < 64,u8 安全
    tile_data.push((y % CHUNK_SIZE) as u8);
    tile_data.extend_from_slice(&player_id.to_le_bytes());
    if !registry.send_to(conn, ServerMessage::ChunkUpdate { cx, cy, tile_data }) {
        tracing::debug!("ChunkUpdate dropped: conn {conn} no longer registered");
    }
}

/// 行军命令结果推送 MoveResult(§10.4):PathFound → success=true + 路径;
/// NoPath/AlreadyMoving → success=false + 空路径。
fn push_move_result(
    state: &GameState,
    net: Option<&ConnectionRegistry>,
    player_id: u32,
    result: MoveResult,
) {
    let Some(registry) = net else { return };
    let Some(conn) = connection_of_player(state, player_id) else {
        return;
    };
    let msg = match result {
        MoveResult::PathFound(path) => ServerMessage::MoveResult {
            success: true,
            path,
        },
        MoveResult::NoPath | MoveResult::AlreadyMoving => ServerMessage::MoveResult {
            success: false,
            path: Vec::new(),
        },
    };
    if !registry.send_to(conn, msg) {
        tracing::debug!("MoveResult dropped: conn {conn} no longer registered");
    }
}

/// 玩家当前绑定的连接 id(离线玩家返回 None,不推送)。
fn connection_of_player(state: &GameState, player_id: u32) -> Option<u64> {
    state.players.get(&player_id).and_then(|p| p.connection_id)
}

/// AOI 更新(§7.2 步骤 2、§12):玩家进入新 chunk 时,推送新增可见 chunk 的
/// ChunkData + EntityData(T5 DoD:两者同时下发)。
///
/// 初始视野由客户端自行 RequestChunk(M4 流程,Connect 时锚定
/// last_aoi_chunk),AOI 只做 chunk 变化时的增量推送(禁令 8:只发变化的
/// chunk);离线玩家(无连接)不推送。
fn update_aoi(
    state: &mut GameState,
    chunk_cache: &ChunkCache,
    config: &ServerConfig,
    net: Option<&ConnectionRegistry>,
) {
    let Some(registry) = net else { return };
    let aoi = ChunkAOI::new(config.aoi_radius_chunks);
    for player in state.players.values_mut() {
        let Some(conn) = player.connection_id else {
            continue;
        };
        let Some(old) = player.last_aoi_chunk else {
            continue;
        };
        let new = (player.x / CHUNK_SIZE, player.y / CHUNK_SIZE);
        if !aoi.needs_update(old.0, old.1, new.0, new.1) {
            continue;
        }
        let old_visible: HashSet<(u16, u16)> =
            aoi.get_visible_chunks(old.0, old.1).into_iter().collect();
        for (cx, cy) in aoi.get_visible_chunks(new.0, new.1) {
            if old_visible.contains(&(cx, cy)) {
                continue; // 原已可见,不重复推送(禁令 8)
            }
            let Some(bytes) = chunk_cache.get_chunk_bytes(cx, cy) else {
                continue; // 超出地图边界(get_visible_chunks 不识图幅)
            };
            let entities = chunk_cache.get_entities_in_chunk(cx, cy);
            match serde_json::to_vec(&entities) {
                Ok(json) => {
                    // ChunkData 与 EntityData 成对下发(DoD:同时下发)。
                    if !registry.send_to(conn, ServerMessage::ChunkData(bytes.to_vec()))
                        || !registry.send_to(conn, ServerMessage::EntityData(json))
                    {
                        tracing::debug!("AOI push dropped: conn {conn} no longer registered");
                        break;
                    }
                }
                Err(e) => tracing::error!("serialize entities for chunk ({cx}, {cy}) failed: {e}"),
            }
        }
        player.last_aoi_chunk = Some(new);
    }
}

/// 所有行军中玩家前进一步(禁令 9:不重算路径,只消费已存路径)。
///
/// `db` 传入时:玩家到达目的地记录 move 事件(§11.3,x/y = 目的地)。
pub fn advance_movements(state: &mut GameState, db: Option<&DbPool>) {
    let tick = state.tick;
    for player in state.players.values_mut() {
        if let Some((x, y)) = player.current_path.pop_front() {
            let from = (player.x, player.y);
            player.x = x;
            player.y = y;
            if player.current_path.is_empty() {
                let event = GameEvent::Move {
                    player_id: player.id,
                    from,
                    to: (x, y),
                };
                if let Some(db) = db {
                    let conn = lock_db(db);
                    if let Err(e) = log_event(&conn, tick, &event) {
                        tracing::warn!("event log failed: {e}");
                    }
                }
                tracing::info!("Player {} arrived at ({}, {})", player.id, x, y);
            }
        }
    }
}

/// 事件记录:DB 异常仅告警——持久化失败不得中断游戏逻辑
/// (禁令 4:SQLite 只做快照与日志,非运行时依赖)。
fn log_event_if(db: Option<&DbPool>, tick: u64, event: GameEvent) {
    let Some(db) = db else { return };
    let conn = lock_db(db);
    if let Err(e) = log_event(&conn, tick, &event) {
        tracing::warn!("event log failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::player::Player;
    use crate::testutil::build_runtime;
    use tokio::sync::mpsc;

    async fn setup() -> (tempfile::TempDir, Arc<RwLock<GameState>>, Arc<ChunkCache>) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = Arc::new(build_runtime(tmp.path(), 1, 1, &[]));
        let state = Arc::new(RwLock::new(GameState::new(1, 1)));
        (tmp, state, cache)
    }

    /// 注册一个带连接的在线玩家,返回 (registry, rx)。
    fn online_player(state_player: &mut Player, conn_id: u64) {
        state_player.connection_id = Some(conn_id);
    }

    #[tokio::test]
    async fn process_tick_increments_counter() {
        let (_tmp, state, cache) = setup().await;
        process_tick(&state, &cache, &ServerConfig::default(), None, None).await;
        process_tick(&state, &cache, &ServerConfig::default(), None, None).await;
        assert_eq!(state.read().await.tick, 2);
    }

    #[tokio::test]
    async fn process_tick_consumes_occupy_command() {
        let (_tmp, state, cache) = setup().await;
        state
            .write()
            .await
            .pending_commands
            .push(GameCommand::Occupy {
                player_id: 1,
                x: 4,
                y: 4,
            });
        process_tick(&state, &cache, &ServerConfig::default(), None, None).await;
        let s = state.read().await;
        assert!(s.pending_commands.is_empty(), "命令队列已清空");
        assert_eq!(s.occupations.get_owner(4, 4), 1, "占地在 tick 中生效");
    }

    #[tokio::test]
    async fn process_tick_consumes_move_command_and_advances() {
        let (_tmp, state, cache) = setup().await;
        state
            .write()
            .await
            .players
            .insert(1, Player::new(1, "p1", 0, 0));
        state
            .write()
            .await
            .pending_commands
            .push(GameCommand::Move {
                player_id: 1,
                target_x: 3,
                target_y: 0,
            });
        // tick 1:命令处理(计算路径)+ 前进一步。
        process_tick(&state, &cache, &ServerConfig::default(), None, None).await;
        assert_eq!(
            (
                state.read().await.players[&1].x,
                state.read().await.players[&1].y
            ),
            (1, 0)
        );
        // tick 2/3/4:继续推进,第 4 tick 后到达 (3,0)。
        for _ in 0..3 {
            process_tick(&state, &cache, &ServerConfig::default(), None, None).await;
        }
        let s = state.read().await;
        assert_eq!((s.players[&1].x, s.players[&1].y), (3, 0));
        assert!(!s.players[&1].is_moving(), "到达后路径清空");
    }

    /// 占地成功 → ChunkUpdate 推送到玩家连接(§10.4)。
    #[tokio::test]
    async fn process_tick_pushes_chunk_update_on_occupy() {
        let (_tmp, state, cache) = setup().await;
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            let mut p = Player::new(1, "p1", 0, 0);
            online_player(&mut p, 42);
            s.players.insert(1, p);
            s.pending_commands.push(GameCommand::Occupy {
                player_id: 1,
                x: 4,
                y: 4,
            });
        }
        process_tick(
            &state,
            &cache,
            &ServerConfig::default(),
            Some(&registry),
            None,
        )
        .await;
        let msg = rx.try_recv().expect("应推送 ChunkUpdate");
        match msg {
            ServerMessage::ChunkUpdate { cx, cy, tile_data } => {
                assert_eq!((cx, cy), (0, 0));
                assert_eq!(
                    tile_data.len(),
                    6,
                    "一条增量记录 = 6 字节(local_x/local_y 各 u8 + owner u32)"
                );
                assert_eq!(tile_data[0], 4, "local_x");
                assert_eq!(tile_data[1], 4, "local_y");
                assert_eq!(
                    u32::from_le_bytes([tile_data[2], tile_data[3], tile_data[4], tile_data[5]]),
                    1,
                    "owner = 占地玩家"
                );
            }
            other => panic!("expected ChunkUpdate, got {other:?}"),
        }
    }

    /// 占地失败(不可通行)不推送;离线玩家不推送。
    #[tokio::test]
    async fn process_tick_no_push_on_failure_or_offline() {
        let (_tmp, state, cache) = setup().await;
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            // 在线玩家占越界 tile → OutOfBounds,不推送。
            let mut p = Player::new(1, "p1", 0, 0);
            online_player(&mut p, 42);
            s.players.insert(1, p);
            s.pending_commands.push(GameCommand::Occupy {
                player_id: 1,
                x: 200,
                y: 200,
            });
            // 离线玩家(无 connection_id)成功占地 → 无人可推送。
            s.players.insert(2, Player::new(2, "p2", 0, 0));
            s.pending_commands.push(GameCommand::Occupy {
                player_id: 2,
                x: 5,
                y: 5,
            });
        }
        process_tick(
            &state,
            &cache,
            &ServerConfig::default(),
            Some(&registry),
            None,
        )
        .await;
        assert!(rx.try_recv().is_err(), "失败/离线均不推送");
        assert_eq!(
            state.read().await.occupations.get_owner(5, 5),
            2,
            "占地本身生效"
        );
    }

    /// 行军命令 → MoveResult(success + 路径)推送到玩家连接。
    #[tokio::test]
    async fn process_tick_pushes_move_result() {
        let (_tmp, state, cache) = setup().await;
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            let mut p = Player::new(1, "p1", 0, 0);
            online_player(&mut p, 42);
            s.players.insert(1, p);
            s.pending_commands.push(GameCommand::Move {
                player_id: 1,
                target_x: 3,
                target_y: 0,
            });
        }
        process_tick(
            &state,
            &cache,
            &ServerConfig::default(),
            Some(&registry),
            None,
        )
        .await;
        let msg = rx.try_recv().expect("应推送 MoveResult");
        match msg {
            ServerMessage::MoveResult { success, path } => {
                assert!(success);
                assert_eq!(path.len(), 3);
                assert_eq!(path.last().copied(), Some((3, 0)));
            }
            other => panic!("expected MoveResult, got {other:?}"),
        }
    }

    #[test]
    fn advance_movements_one_step_per_call() {
        let mut state = GameState::new(1, 1);
        let mut p = Player::new(1, "p1", 0, 0);
        p.current_path = [(1, 0), (2, 0), (3, 0)].into();
        state.players.insert(1, p);
        advance_movements(&mut state, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (1, 0));
        advance_movements(&mut state, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (2, 0));
        advance_movements(&mut state, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (3, 0));
        advance_movements(&mut state, None);
        assert_eq!(
            (state.players[&1].x, state.players[&1].y),
            (3, 0),
            "路径耗尽后停留"
        );
    }

    /// AOI(T5 DoD):玩家进入新 chunk → 推送新增可见 chunk 的
    /// ChunkData + EntityData(成对、只发新增)。
    #[tokio::test]
    async fn process_tick_pushes_aoi_on_chunk_change() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = Arc::new(build_runtime(tmp.path(), 4, 1, &[]));
        let state = Arc::new(RwLock::new(GameState::new(4, 1)));
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            let mut p = Player::new(1, "p1", 63, 0); // chunk (0,0)
            p.connection_id = Some(42);
            p.last_aoi_chunk = Some((0, 0));
            p.current_path = [(64, 0)].into(); // 下一 tick 进入 chunk (1,0)
            s.players.insert(1, p);
        }
        process_tick(
            &state,
            &cache,
            &ServerConfig::default(),
            Some(&registry),
            None,
        )
        .await;
        // 半径 2:(0,0) 可见 {(0,0),(1,0),(2,0)},(1,0) 新增 (3,0)。
        match rx.try_recv().expect("应推送 ChunkData") {
            ServerMessage::ChunkData(bytes) => {
                let chunk = map_core::codec::decode(&bytes).expect("decode");
                assert_eq!((chunk.coord.cx, chunk.coord.cy), (3, 0));
            }
            other => panic!("expected ChunkData, got {other:?}"),
        }
        match rx.try_recv().expect("EntityData 应与 ChunkData 成对") {
            ServerMessage::EntityData(json) => {
                let entities: Vec<map_core::Entity> =
                    serde_json::from_slice(&json).expect("EntityData JSON");
                assert!(entities.is_empty());
            }
            other => panic!("expected EntityData, got {other:?}"),
        }
        assert!(rx.try_recv().is_err(), "只推送新增可见 chunk");
        let s = state.read().await;
        assert_eq!(s.players[&1].last_aoi_chunk, Some((1, 0)), "锚点更新");
    }

    /// AOI:chunk 未变化 / 玩家离线均不推送。
    #[tokio::test]
    async fn process_tick_no_aoi_push_when_offline_or_same_chunk() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = Arc::new(build_runtime(tmp.path(), 4, 1, &[]));
        let state = Arc::new(RwLock::new(GameState::new(4, 1)));
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            // 玩家 1:在线但 chunk 未变化。
            let mut p1 = Player::new(1, "p1", 10, 0);
            p1.connection_id = Some(42);
            p1.last_aoi_chunk = Some((0, 0));
            p1.current_path = [(11, 0)].into();
            // 玩家 2:跨 chunk 但离线。
            let mut p2 = Player::new(2, "p2", 63, 0);
            p2.last_aoi_chunk = Some((0, 0));
            p2.current_path = [(64, 0)].into();
            s.players.insert(1, p1);
            s.players.insert(2, p2);
        }
        process_tick(
            &state,
            &cache,
            &ServerConfig::default(),
            Some(&registry),
            None,
        )
        .await;
        assert!(rx.try_recv().is_err(), "chunk 未变/离线均不推送");
    }
}
