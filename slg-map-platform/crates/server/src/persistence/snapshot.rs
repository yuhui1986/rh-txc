//! 快照生成/恢复(M5 详细设计 §11.2)。
//!
//! 序列化格式:JSON(一期定型);只序列化非零项(禁令 7),
//! 避免 314 万格全量序列化。
//!
//! JSON 布局(服务端定义,设计只锁定"JSON + 只含非零项"):
//!
//! ```json
//! {
//!   "version": 3,
//!   "tick": 123,
//!   "chunks_x": 32,
//!   "chunks_y": 24,
//!   "factions": [
//!     { "id": 1, "name": "魏", "color": [52,73,134], "resources": {...}, "diplomacy": {...}, "controlled_tiles": 1234 }
//!   ],
//!   "players": [
//!     { "id": 1, "name": "player_1", "faction_id": 1, "x": 10, "y": 20, "current_path": [[11, 20]] }
//!   ],
//!   "occupations": [[10, 20, 1]]
//!   "entities": [ { "id": 1, "kind": "County", "owner": 1, "props": { "hp": "800" } } ],
//!   "faction_territory": [[10, 20, 1]]
//! }
//! ```
//!
//! - `Player.occupied_tiles` 不序列化:恢复时从 occupations 经
//!   `OccupationMap::get_player_tiles` 推导,避免双数据源不一致。
//! - `connection_id` 不序列化:恢复后玩家一律离线(None),等待重连绑定。
use std::collections::{HashMap, VecDeque};

use rusqlite::{params, Connection};

use map_core::{AiBlueprint, DiplomacyStatus, FactionResources};

use crate::error::PersistenceError;
use crate::state::faction::FactionState;
use crate::state::game_state::GameState;
use crate::state::player::Player;

use super::sqlite::rfc3339_utc;

/// 快照格式版本(不匹配时拒绝恢复)。
const SNAPSHOT_VERSION: u32 = 3;

/// 快照 JSON 结构。
#[derive(serde::Serialize, serde::Deserialize)]
struct SnapshotData {
    version: u32,
    tick: u64,
    chunks_x: u16,
    chunks_y: u16,
    #[serde(default)]
    factions: Vec<FactionSnap>,
    players: Vec<PlayerSnap>,
    /// 仅非零占领项 (x, y, owner)。
    occupations: Vec<(u16, u16, u32)>,
    /// M7: 运行时实体列表(城池 hp/garrison 等 props 跨重启保持)。
    #[serde(default)]
    entities: Vec<map_core::Entity>,
    /// M7: 仅非零势力领地项 (x, y, faction_id)。
    #[serde(default)]
    faction_territory: Vec<(u16, u16, u32)>,
}

/// 势力快照(M6 新增)。
#[derive(serde::Serialize, serde::Deserialize)]
struct FactionSnap {
    id: u16,
    name: String,
    color: [u8; 3],
    resources: FactionResources,
    ai_blueprint: AiBlueprint,
    diplomacy: HashMap<u16, DiplomacyStatus>,
    controlled_tiles: u32,
}

/// 玩家快照(connection_id/occupied_tiles 不入快照,见模块头)。
#[derive(serde::Serialize, serde::Deserialize)]
struct PlayerSnap {
    id: u32,
    name: String,
    #[serde(default)]
    faction_id: u16,
    x: u16,
    y: u16,
    current_path: Vec<(u16, u16)>,
}

/// 生成快照(GameState → JSON → SQLite BLOB,§11.2)。
///
/// 只序列化非零占用项(禁令 7)。
pub fn create_snapshot(conn: &Connection, state: &GameState) -> Result<(), PersistenceError> {
    let mut players: Vec<&Player> = state.players.values().collect();
    players.sort_by_key(|p| p.id); // HashMap 迭代序不固定,排序保证快照确定性
    let mut factions: Vec<&FactionState> = state.factions.values().collect();
    factions.sort_by_key(|f| f.id);
    let data = SnapshotData {
        version: SNAPSHOT_VERSION,
        tick: state.tick,
        chunks_x: state.occupations.chunks_x(),
        chunks_y: state.occupations.chunks_y(),
        factions: factions
            .into_iter()
            .map(|f| FactionSnap {
                id: f.id,
                name: f.name.clone(),
                color: f.color,
                resources: f.resources.clone(),
                ai_blueprint: f.ai_blueprint,
                diplomacy: f.diplomacy.clone(),
                controlled_tiles: f.controlled_tiles,
            })
            .collect(),
        players: players
            .into_iter()
            .map(|p| PlayerSnap {
                id: p.id,
                name: p.name.clone(),
                faction_id: p.faction_id,
                x: p.x,
                y: p.y,
                current_path: p.current_path.iter().copied().collect(),
            })
            .collect(),
        occupations: state.occupations.occupied_tiles(),
        entities: state.entities.clone(),
        faction_territory: state.faction_territory.occupied_tiles(),
    };
    let json = serde_json::to_vec(&data)
        .map_err(|e| PersistenceError::SerializationError(e.to_string()))?;
    conn.execute(
        "INSERT INTO snapshots (tick, created_at, data) VALUES (?1, ?2, ?3)",
        params![
            i64::try_from(state.tick).unwrap_or(i64::MAX),
            rfc3339_utc(std::time::SystemTime::now()),
            json
        ],
    )?;
    Ok(())
}

/// 从最新快照恢复(§11.2);无快照返回 Ok(None)。
///
/// 恢复语义:
/// - `connection_id` 一律 None(等待重连),`pending_commands` 为空;
/// - `Player.occupied_tiles` 从 occupations 推导(单一数据源);
/// - 越界占用项被 OccupationMap 按无害空操作忽略(防御性)。
/// - version 1 快照(无 factions)恢复时 factions 为空(向后兼容)。
pub fn restore_snapshot(conn: &Connection) -> Result<Option<GameState>, PersistenceError> {
    let mut stmt = conn.prepare("SELECT data FROM snapshots ORDER BY id DESC LIMIT 1")?;
    let blob = match stmt.query_row([], |r| r.get::<_, Vec<u8>>(0)) {
        Ok(d) => d,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let snap: SnapshotData = serde_json::from_slice(&blob)
        .map_err(|e| PersistenceError::SnapshotCorrupted(e.to_string()))?;
    // 向后兼容:version 1/2/3 均支持(v3 新增 entities/faction_territory,旧快照缺省为空)。
    if snap.version != 1 && snap.version != 2 && snap.version != 3 {
        return Err(PersistenceError::SnapshotCorrupted(format!(
            "unsupported snapshot version {}",
            snap.version
        )));
    }
    let mut state = GameState::new(snap.chunks_x, snap.chunks_y);
    state.tick = snap.tick;
    // 恢复 factions(M6)
    for fs in &snap.factions {
        state.factions.insert(
            fs.id,
            FactionState {
                id: fs.id,
                name: fs.name.clone(),
                color: fs.color,
                resources: fs.resources.clone(),
                ai_blueprint: fs.ai_blueprint,
                diplomacy: fs.diplomacy.clone(),
                players: Vec::new(),
                controlled_tiles: fs.controlled_tiles,
            },
        );
    }
    for &(x, y, owner) in &snap.occupations {
        if owner != 0 {
            state.occupations.occupy(x, y, owner);
        }
    }
    // M7: 恢复运行时实体(v3 快照携带;v1/v2 快照为空 → seed_from_cache 从 entities.json 装载)。
    state.entities = snap.entities.clone();
    // M7: 恢复势力领地。
    for &(x, y, faction_id) in &snap.faction_territory {
        if faction_id != 0 {
            state.faction_territory.occupy(x, y, faction_id);
        }
    }
    for p in snap.players {
        let mut player = Player::new(p.id, p.name, p.x, p.y);
        player.faction_id = p.faction_id;
        player.current_path = VecDeque::from(p.current_path);
        player.occupied_tiles = state.occupations.get_player_tiles(p.id);
        // 恢复 faction players 列表
        if p.faction_id != 0 {
            if let Some(faction) = state.factions.get_mut(&p.faction_id) {
                faction.players.push(p.id);
            }
        }
        state.players.insert(p.id, player);
    }
    Ok(Some(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::sqlite::init_schema;

    fn in_memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        init_schema(&conn).expect("schema");
        conn
    }

    /// §13 用例(snapshot_create_restore):快照保存→恢复数据一致。
    #[test]
    fn snapshot_create_restore() {
        let conn = in_memory_db();
        let mut state = GameState::new(2, 2);
        state.tick = 42;
        state.occupations.occupy(0, 0, 1);
        state.occupations.occupy(63, 63, 1);
        state.occupations.occupy(64, 0, 2); // 跨 chunk
        let mut p1 = Player::new(1, "alice", 0, 0);
        p1.faction_id = 1;
        p1.occupied_tiles = vec![(0, 0), (63, 63)];
        p1.connection_id = Some(99); // 不应入快照
        let mut p2 = Player::new(2, "bob", 64, 0);
        p2.occupied_tiles = vec![(64, 0)];
        p2.current_path = VecDeque::from(vec![(65, 0), (66, 0)]);
        state.players.insert(1, p1);
        state.players.insert(2, p2);

        // 添加势力
        state.factions.insert(
            1,
            FactionState {
                id: 1,
                name: "魏".to_owned(),
                color: [52, 73, 134],
                resources: FactionResources::default(),
                ai_blueprint: AiBlueprint::None,
                diplomacy: HashMap::new(),
                players: vec![1],
                controlled_tiles: 2,
            },
        );

        create_snapshot(&conn, &state).expect("create");
        let restored = restore_snapshot(&conn)
            .expect("restore")
            .expect("snapshot present");

        assert_eq!(restored.tick, 42);
        assert_eq!(restored.occupations.chunks_x(), 2);
        assert_eq!(restored.occupations.chunks_y(), 2);
        assert_eq!(restored.occupations.get_owner(0, 0), 1);
        assert_eq!(restored.occupations.get_owner(63, 63), 1);
        assert_eq!(restored.occupations.get_owner(64, 0), 2);
        assert_eq!(restored.occupations.occupied_count(), 3);

        let r1 = &restored.players[&1];
        assert_eq!(r1.name, "alice");
        assert_eq!(r1.faction_id, 1, "faction_id 应恢复");
        assert_eq!((r1.x, r1.y), (0, 0));
        assert_eq!(
            r1.occupied_tiles,
            vec![(0, 0), (63, 63)],
            "从 occupations 推导"
        );
        assert!(r1.connection_id.is_none(), "恢复后离线");
        assert!(!r1.is_moving());

        let r2 = &restored.players[&2];
        assert_eq!(r2.name, "bob");
        assert_eq!(
            r2.current_path.iter().copied().collect::<Vec<_>>(),
            vec![(65, 0), (66, 0)]
        );
        assert!(restored.pending_commands.is_empty());

        // 验证势力恢复
        assert_eq!(restored.factions.len(), 1);
        let f1 = &restored.factions[&1];
        assert_eq!(f1.name, "魏");
        assert_eq!(f1.color, [52, 73, 134]);
        assert_eq!(f1.controlled_tiles, 2);
        assert_eq!(f1.players, vec![1]);
    }

    #[test]
    fn restore_empty_db_returns_none() {
        let conn = in_memory_db();
        assert!(restore_snapshot(&conn).expect("restore").is_none());
    }

    #[test]
    fn restore_returns_latest_snapshot() {
        let conn = in_memory_db();
        let mut s1 = GameState::new(1, 1);
        s1.tick = 10;
        s1.occupations.occupy(1, 1, 1);
        create_snapshot(&conn, &s1).expect("create 1");

        let mut s2 = GameState::new(1, 1);
        s2.tick = 20;
        s2.occupations.occupy(2, 2, 2);
        create_snapshot(&conn, &s2).expect("create 2");

        let restored = restore_snapshot(&conn).expect("restore").expect("present");
        assert_eq!(restored.tick, 20);
        assert_eq!(restored.occupations.get_owner(1, 1), 0, "旧快照数据不残留");
        assert_eq!(restored.occupations.get_owner(2, 2), 2);
    }

    #[test]
    fn create_only_serializes_nonzero_items() {
        let conn = in_memory_db();
        let mut state = GameState::new(4, 4); // 16 chunk,105536 格
        state.occupations.occupy(5, 5, 1);
        state.occupations.occupy(200, 100, 3);
        create_snapshot(&conn, &state).expect("create");
        let json: Vec<u8> = conn
            .query_row("SELECT data FROM snapshots", [], |r| r.get(0))
            .expect("row");
        let snap: SnapshotData = serde_json::from_slice(&json).expect("parse");
        assert_eq!(snap.occupations.len(), 2, "只含非零项");
        assert_eq!(snap.occupations, vec![(5, 5, 1), (200, 100, 3)]);
    }

    #[test]
    fn restore_corrupted_json_is_error() {
        let conn = in_memory_db();
        conn.execute(
            "INSERT INTO snapshots (tick, created_at, data) VALUES (1, 'x', ?1)",
            params![b"not json".to_vec()],
        )
        .expect("insert garbage");
        match restore_snapshot(&conn) {
            Err(PersistenceError::SnapshotCorrupted(_)) => {}
            Ok(_) => panic!("expected SnapshotCorrupted, got Ok"),
            Err(e) => panic!("expected SnapshotCorrupted, got Err({e:?})"),
        }
    }

    #[test]
    fn restore_unknown_version_is_error() {
        let conn = in_memory_db();
        let bad = serde_json::json!({
            "version": 99,
            "tick": 0,
            "chunks_x": 1,
            "chunks_y": 1,
            "factions": [],
            "players": [],
            "occupations": []
        });
        conn.execute(
            "INSERT INTO snapshots (tick, created_at, data) VALUES (0, 'x', ?1)",
            params![serde_json::to_vec(&bad).expect("serialize")],
        )
        .expect("insert");
        match restore_snapshot(&conn) {
            Err(PersistenceError::SnapshotCorrupted(msg)) => {
                assert!(msg.contains("version"));
            }
            Ok(_) => panic!("expected SnapshotCorrupted, got Ok"),
            Err(e) => panic!("expected SnapshotCorrupted, got Err({e:?})"),
        }
    }

    /// M6: version 1 快照(无 factions)恢复时 factions 为空(向后兼容)。
    #[test]
    fn restore_v1_snapshot_backward_compatible() {
        let conn = in_memory_db();
        // 手动插入 version 1 格式快照(无 factions 字段)
        let v1 = serde_json::json!({
            "version": 1,
            "tick": 100,
            "chunks_x": 1,
            "chunks_y": 1,
            "players": [
                { "id": 1, "name": "alice", "x": 5, "y": 10, "current_path": [] }
            ],
            "occupations": [[5, 10, 1]]
        });
        conn.execute(
            "INSERT INTO snapshots (tick, created_at, data) VALUES (100, 'x', ?1)",
            params![serde_json::to_vec(&v1).expect("serialize")],
        )
        .expect("insert");
        let restored = restore_snapshot(&conn).expect("restore").expect("present");
        assert_eq!(restored.tick, 100);
        assert!(restored.factions.is_empty(), "v1 快照恢复后 factions 为空");
        assert_eq!(restored.players.len(), 1);
        let p = &restored.players[&1];
        assert_eq!(p.faction_id, 0, "v1 快照无 faction_id,默认 0");
    }

    /// M6: server_faction_in_snapshot — 快照包含 factions;恢复后 FactionState 正确。
    #[test]
    fn snapshot_factions_round_trip() {
        let conn = in_memory_db();
        let mut state = GameState::new(1, 1);
        state.tick = 99;

        let mut diplomacy = HashMap::new();
        diplomacy.insert(2, DiplomacyStatus::Hostile);

        state.factions.insert(
            1,
            FactionState {
                id: 1,
                name: "魏".to_owned(),
                color: [52, 73, 134],
                resources: FactionResources {
                    food: 600,
                    wood: 400,
                    stone: 350,
                    iron: 250,
                },
                ai_blueprint: AiBlueprint::Aggressive,
                diplomacy: diplomacy.clone(),
                players: vec![],
                controlled_tiles: 42,
            },
        );

        create_snapshot(&conn, &state).expect("create");
        let restored = restore_snapshot(&conn).expect("restore").expect("present");

        assert_eq!(restored.factions.len(), 1);
        let f = &restored.factions[&1];
        assert_eq!(f.name, "魏");
        assert_eq!(f.color, [52, 73, 134]);
        assert_eq!(f.resources.food, 600);
        assert_eq!(f.ai_blueprint, AiBlueprint::Aggressive);
        assert_eq!(f.diplomacy.get(&2), Some(&DiplomacyStatus::Hostile));
        assert_eq!(f.controlled_tiles, 42);
    }
}
