//! Tick 处理器(M5 详细设计 §7.2)。

use std::collections::{HashMap, HashSet};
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
use crate::systems::event_engine::tick_events;
use crate::systems::garrison::{tick_garrison, tick_territory_expansion};
use crate::systems::movement::{process_move, MoveResult};
use crate::systems::occupation::{
    process_city_capture, process_occupy, CityCaptureResult, OccupyResult,
};
use crate::systems::victory::check_victory;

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

    // M11: AI 决策(§6.2)——在处理玩家命令前执行 AI 决策。
    {
        let _ai_results = crate::systems::ai_tick::tick_ai(&mut state, chunk_cache);
        // AI 结果后续由战报模块消费(T3)。
    }

    // 1. 处理待处理命令
    let commands = std::mem::take(&mut state.pending_commands);
    for cmd in commands {
        match cmd {
            GameCommand::Occupy { player_id, x, y } => {
                // M6 修复(审查报告问题 #4):跨势力占地需落库 faction_occupy。
                // 先读旧归属与双方势力,再执行占地,成功后判定是否跨势力。
                let old_owner = state.occupations.get_owner(x, y);
                let old_faction_id = if old_owner != 0 {
                    state
                        .players
                        .get(&old_owner)
                        .map(|p| p.faction_id)
                        .unwrap_or(0)
                } else {
                    0
                };
                let new_faction_id = state
                    .players
                    .get(&player_id)
                    .map(|p| p.faction_id)
                    .unwrap_or(0);
                let result = process_occupy(&mut state, chunk_cache, player_id, x, y);
                if result == OccupyResult::Success {
                    push_chunk_update(&state, net, player_id, x, y);
                    log_event_if(db, state.tick, GameEvent::Occupy { player_id, x, y });
                    // M6 审查 #7 修正:faction_occupy 仅记录"从其他玩家手中跨势力夺取";
                    // 占领无主地(old_owner == 0)由 Occupy 事件覆盖,不算跨势力事件。
                    if old_owner != 0 && old_owner != player_id && old_faction_id != new_faction_id
                    {
                        log_event_if(
                            db,
                            state.tick,
                            GameEvent::FactionOccupy {
                                player_id,
                                x,
                                y,
                                old_faction_id,
                                new_faction_id,
                            },
                        );
                    }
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
            GameCommand::AttackCity {
                player_id,
                x,
                y,
                attack_power,
            } => {
                // M7 修复(审查报告问题 #2/#3):城池占领接入生产路径。
                // 按 footprint 覆盖检测命中实体(i32 算术防溢出)。
                let faction_id = state
                    .players
                    .get(&player_id)
                    .map(|p| p.faction_id)
                    .unwrap_or(0);
                let hit = state.entities.iter().position(|e| {
                    e.footprint.iter().any(|(dx, dy)| {
                        i32::from(e.x) + i32::from(*dx) == i32::from(x)
                            && i32::from(e.y) + i32::from(*dy) == i32::from(y)
                    })
                });
                let msg = match hit {
                    Some(idx) => {
                        let entity_id = state.entities[idx].id;
                        let old_owner = state.entities[idx].owner;
                        let result = process_city_capture(
                            &mut state.entities[idx],
                            faction_id,
                            attack_power,
                        );
                        // 易主 → city_capture 事件 + 日志。
                        let new_owner = state.entities[idx].owner;
                        if old_owner != new_owner {
                            tracing::info!(
                                "city capture: player {player_id} (faction {new_owner}) took city {entity_id} at ({x}, {y}) from faction {old_owner}"
                            );
                            log_event_if(
                                db,
                                state.tick,
                                GameEvent::CityCapture {
                                    player_id,
                                    x,
                                    y,
                                    old_faction_id: old_owner,
                                    new_faction_id: new_owner,
                                },
                            );
                        }
                        let entity = &state.entities[idx];
                        let hp = parse_prop_u32(entity, "hp");
                        let garrison = parse_prop_u32(entity, "garrison");
                        ServerMessage::CityCaptureResult {
                            entity_id,
                            result: city_capture_result_code(result),
                            hp,
                            garrison,
                            owner: entity.owner,
                        }
                    }
                    None => ServerMessage::CityCaptureResult {
                        entity_id: 0,
                        result: city_capture_result_code(CityCaptureResult::NotCity),
                        hp: 0,
                        garrison: 0,
                        owner: 0,
                    },
                };
                push_city_capture_result(&state, net, player_id, msg);
            }
        }
    }

    // 行军推进:每 tick 一步(§9);到达时记录 move 事件。
    advance_movements(&mut state, chunk_cache, db);

    // 4. M7: 守军恢复
    tick_garrison(&mut state);

    // 5. M7: 势力范围扩张(审查 #9:写入 faction_territory,不再污染 occupations);
    //    新归属 tile 广播 ChunkUpdate 给全部在线连接(owner=faction_id)。
    let expanded = tick_territory_expansion(&mut state, chunk_cache);
    broadcast_territory_updates(net, &expanded);

    // 2. AOI 更新:进入新 chunk → 推送新增可见 chunk(§12,T5)。
    update_aoi(&mut state, chunk_cache, config, net);

    // 6. M8: 胜利条件检查(禁令 5:仅 game_over 为 None 时执行)。
    if state.game_over.is_none() {
        if let Some(info) = check_victory(&state, chunk_cache) {
            tracing::info!(
                "Game over: Faction {} wins ({})",
                info.winner_faction_id,
                info.condition
            );
            state.game_over = Some(info);
        }
    }

    // 7. M8: 事件引擎检查
    if state.game_over.is_none() {
        let event_results = tick_events(&mut state, chunk_cache);
        for result in &event_results {
            tracing::info!("Event action executed: {:?}", result);
        }
    }

    // 3. 快照检查:由 run_tick_loop 墙钟计时(T4)
}

/// 占地成功后向该玩家连接推送 ChunkUpdate(§10.4)。
/// tile_data = [(local_x: u8, local_y: u8, owner: u32 LE)](见 protocol 模块头)。
///
/// M6 修复(审查报告问题 #5):owner 语义为 **faction_id**(M6 §7.2:
/// "ChunkUpdate 的 owner 字段即 faction_id"),客户端按 id→color 查表着色;
/// 无势力玩家占地 owner=0,客户端不覆盖。布局保持 6 字节/tile 不变。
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
    let faction_id = state
        .players
        .get(&player_id)
        .map(|p| p.faction_id)
        .unwrap_or(0);
    let cx = x / CHUNK_SIZE;
    let cy = y / CHUNK_SIZE;
    let mut tile_data = Vec::with_capacity(6);
    tile_data.push((x % CHUNK_SIZE) as u8); // chunk 内局部坐标 < 64,u8 安全
    tile_data.push((y % CHUNK_SIZE) as u8);
    tile_data.extend_from_slice(&u32::from(faction_id).to_le_bytes());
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

/// CityCaptureResult → 协议 result 码(模块头:0=Captured, 1=Defended,
/// 2=AlreadyOwned, 3=DestroyedAndCapped, 4=NotCity)。
fn city_capture_result_code(result: CityCaptureResult) -> u8 {
    match result {
        CityCaptureResult::Captured => 0,
        CityCaptureResult::Defended => 1,
        CityCaptureResult::AlreadyOwned => 2,
        CityCaptureResult::DestroyedAndCapped => 3,
        CityCaptureResult::NotCity => 4,
    }
}

/// 读取实体数值属性(缺省/非法 → 0)。
fn parse_prop_u32(entity: &map_core::Entity, key: &str) -> u32 {
    entity
        .props
        .get(key)
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

/// 城池攻击结算后向攻击者连接推送 CityCaptureResult(M7,仿 push_chunk_update)。
fn push_city_capture_result(
    state: &GameState,
    net: Option<&ConnectionRegistry>,
    player_id: u32,
    msg: ServerMessage,
) {
    let Some(registry) = net else { return };
    let Some(conn) = connection_of_player(state, player_id) else {
        return;
    };
    if !registry.send_to(conn, msg) {
        tracing::debug!("CityCaptureResult dropped: conn {conn} no longer registered");
    }
}

/// 领地扩张后向所有在线连接广播 ChunkUpdate(M7 §5.3):按 chunk 分组,
/// 6 字节/tile(local_x, local_y, owner=faction_id u32 LE),复用 §10.4 布局。
fn broadcast_territory_updates(net: Option<&ConnectionRegistry>, changed: &[(u16, u16, u16)]) {
    let Some(registry) = net else { return };
    if changed.is_empty() || registry.is_empty() {
        return;
    }
    let mut by_chunk: HashMap<(u16, u16), Vec<u8>> = HashMap::new();
    for &(x, y, faction_id) in changed {
        let entry = by_chunk
            .entry((x / CHUNK_SIZE, y / CHUNK_SIZE))
            .or_default();
        entry.push((x % CHUNK_SIZE) as u8);
        entry.push((y % CHUNK_SIZE) as u8);
        entry.extend_from_slice(&u32::from(faction_id).to_le_bytes());
    }
    for ((cx, cy), tile_data) in by_chunk {
        let sent = registry.broadcast(&ServerMessage::ChunkUpdate { cx, cy, tile_data });
        tracing::debug!("territory broadcast chunk ({cx}, {cy}) to {sent} conns");
    }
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
pub fn advance_movements(state: &mut GameState, chunk_cache: &ChunkCache, db: Option<&DbPool>) {
    const BASE_SPEED: u16 = 100;
    const MAX_MOVE_POINTS: u16 = 200;
    let tick = state.tick;
    for player in state.players.values_mut() {
        player.move_points = player
            .move_points
            .saturating_add(BASE_SPEED)
            .min(MAX_MOVE_POINTS);
        while player.move_points > 0 {
            let Some(&(nx, ny)) = player.current_path.front() else {
                break;
            };
            let terrain = chunk_cache.get_terrain(nx, ny);
            let mc = map_core::move_cost::compute_move_cost(terrain, 0);
            if mc == 0 || mc > player.move_points {
                break;
            }
            player.move_points -= mc;
            player.current_path.pop_front();
            let from = (player.x, player.y);
            player.x = nx;
            player.y = ny;
            if player.current_path.is_empty() {
                let event = GameEvent::Move {
                    player_id: player.id,
                    from,
                    to: (nx, ny),
                };
                if let Some(db) = db {
                    let conn = lock_db(db);
                    if let Err(e) = log_event(&conn, tick, &event) {
                        tracing::warn!("event log failed: {e}");
                    }
                }
                tracing::info!("Player {} arrived at ({}, {})", player.id, nx, ny);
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
    ///
    /// M6 修复(审查报告问题 #5):owner = 占地玩家的 **faction_id**。
    #[tokio::test]
    async fn process_tick_pushes_chunk_update_on_occupy() {
        let (_tmp, state, cache) = setup().await;
        let registry = ConnectionRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(42, tx);
        {
            let mut s = state.write().await;
            let mut p = Player::new(1, "p1", 0, 0);
            p.faction_id = 3;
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
                    3,
                    "owner = 占地玩家的 faction_id(M6 §7.2)"
                );
            }
            other => panic!("expected ChunkUpdate, got {other:?}"),
        }
    }

    /// M6 §7.2:无势力玩家占地 → owner=0(客户端不覆盖)。
    #[tokio::test]
    async fn process_tick_chunk_update_owner_zero_without_faction() {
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
                x: 6,
                y: 6,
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
        match rx.try_recv().expect("应推送 ChunkUpdate") {
            ServerMessage::ChunkUpdate { tile_data, .. } => {
                assert_eq!(
                    u32::from_le_bytes([tile_data[2], tile_data[3], tile_data[4], tile_data[5]]),
                    0,
                    "无势力玩家 → owner=0"
                );
            }
            other => panic!("expected ChunkUpdate, got {other:?}"),
        }
    }

    /// M6 修复(审查报告问题 #4):跨势力占地在 tick 层落库 faction_occupy
    /// (含 old/new faction_id);同势力抢占被拒绝且不产生事件。
    #[tokio::test]
    async fn process_tick_logs_faction_occupy_event() {
        let (_tmp, state, cache) = setup().await;
        let db_dir = tempfile::tempdir().expect("db tempdir");
        let db = crate::persistence::sqlite::open_db(
            db_dir.path().join("game.db").to_str().expect("utf8"),
        )
        .expect("open db");
        {
            let mut s = state.write().await;
            s.factions.insert(
                1,
                crate::state::faction::FactionState {
                    id: 1,
                    name: "魏".to_owned(),
                    color: [52, 73, 134],
                    resources: map_core::FactionResources::default(),
                    ai_blueprint: map_core::AiBlueprint::None,
                    diplomacy: std::collections::HashMap::new(),
                    players: vec![1],
                    controlled_tiles: 0,
                },
            );
            s.factions.insert(
                2,
                crate::state::faction::FactionState {
                    id: 2,
                    name: "吴".to_owned(),
                    color: [180, 50, 50],
                    resources: map_core::FactionResources::default(),
                    ai_blueprint: map_core::AiBlueprint::None,
                    diplomacy: std::collections::HashMap::new(),
                    players: vec![2],
                    controlled_tiles: 0,
                },
            );
            let mut p1 = Player::new(1, "p1", 0, 0);
            p1.faction_id = 1;
            let mut p2 = Player::new(2, "p2", 0, 0);
            p2.faction_id = 2;
            s.players.insert(1, p1);
            s.players.insert(2, p2);
            // tick 1:玩家 1 占地 (10, 10)。
            s.pending_commands.push(GameCommand::Occupy {
                player_id: 1,
                x: 10,
                y: 10,
            });
        }
        process_tick(&state, &cache, &ServerConfig::default(), None, Some(&db)).await;
        {
            let mut s = state.write().await;
            // tick 2:跨势力玩家 2 夺取 (10, 10)。
            s.pending_commands.push(GameCommand::Occupy {
                player_id: 2,
                x: 10,
                y: 10,
            });
        }
        process_tick(&state, &cache, &ServerConfig::default(), None, Some(&db)).await;
        assert_eq!(
            state.read().await.occupations.get_owner(10, 10),
            2,
            "跨势力夺取生效"
        );
        let conn = crate::persistence::sqlite::lock_db(&db);
        let (count, old_f, new_f): (i64, Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT COUNT(*), MIN(old_faction_id), MIN(new_faction_id)
                 FROM event_log WHERE event_type = 'faction_occupy'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("query");
        assert_eq!(count, 1, "跨势力占地记录一条 faction_occupy");
        assert_eq!(old_f, Some(1));
        assert_eq!(new_f, Some(2));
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
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = build_runtime(tmp.path(), 1, 1, &[]);
        let mut state = GameState::new(1, 1);
        let mut p = Player::new(1, "p1", 0, 0);
        p.current_path = [(1, 0), (2, 0), (3, 0)].into();
        state.players.insert(1, p);
        advance_movements(&mut state, &cache, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (1, 0));
        advance_movements(&mut state, &cache, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (2, 0));
        advance_movements(&mut state, &cache, None);
        assert_eq!((state.players[&1].x, state.players[&1].y), (3, 0));
        advance_movements(&mut state, &cache, None);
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
