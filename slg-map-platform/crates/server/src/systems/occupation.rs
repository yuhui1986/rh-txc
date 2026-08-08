//! 占地系统(M5 详细设计 §8)。
use map_core::gen::terrain::{TERRAIN_RIVER, TERRAIN_SEA};

use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;
use crate::state::player::Player;
use map_core::Entity;

/// 占地判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum OccupyResult {
    Success,
    NotPassable,
    AlreadyOccupied(u32), // 被谁占领
    OutOfBounds,
}

/// 占地判定(服务端权威,§8):
/// 1. 目标 tile 必须可通行。
///    注意:可通行契约 bit0=1 可通行(map-core `apply_walk_flags` /
///    wasm path §4.2 / M4 客户端三处锁定)。M5 §8 原文 "flags bit0 == 0"
///    与该契约相反,按实际数据契约实现;裁决见 M5 任务执行记录 T0/T1 备注。
/// 2. 目标 tile 不在河/海上(河 terrain=3 但 bit0=1 可通行,需单独拒绝)。
/// 3. 目标 tile 被其他玩家占领时:同势力(含双方均无势力)拒绝
///    (M5 一期不做争夺);跨势力允许夺取(M6 附录 A 步骤 6),
///    成功后记录 faction_occupy 事件。重占自己 tile 等同成功。
/// 4. 一期不校验占地距离(简化规则);距离/邻接限制二期引入。
/// 5. 通过判定后,更新 OccupationMap 与 Player.occupied_tiles。
/// 6. M6:跨势力占地记录 faction_occupy 事件,更新 FactionState.controlled_tiles。
pub fn process_occupy(
    state: &mut GameState,
    chunk_cache: &ChunkCache,
    player_id: u32,
    x: u16,
    y: u16,
) -> OccupyResult {
    let manifest = chunk_cache.manifest();
    if x >= manifest.width || y >= manifest.height {
        return OccupyResult::OutOfBounds;
    }
    if chunk_cache.get_flags(x, y) & 0x01 == 0 {
        return OccupyResult::NotPassable;
    }
    if matches!(chunk_cache.get_terrain(x, y), TERRAIN_RIVER | TERRAIN_SEA) {
        return OccupyResult::NotPassable;
    }
    let owner = state.occupations.get_owner(x, y);
    if owner != 0 && owner != player_id {
        // M6 修复(审查报告问题 #4、附录 A 步骤 6):跨势力占地允许夺取;
        // 同势力(含双方均无势力)内部占地仍按 M5 规则 3 拒绝。
        let owner_faction = state.players.get(&owner).map(|p| p.faction_id).unwrap_or(0);
        let attacker_faction = state
            .players
            .get(&player_id)
            .map(|p| p.faction_id)
            .unwrap_or(0);
        if owner_faction == attacker_faction {
            return OccupyResult::AlreadyOccupied(owner);
        }
        // 跨势力夺取:tile 从旧所有者 occupied_tiles 移除。
        if let Some(old_player) = state.players.get_mut(&owner) {
            old_player.occupied_tiles.retain(|t| *t != (x, y));
        }
    }
    // 命令均来自已注册连接(T3 Connect);此处兜底自动注册,原型容错。
    state
        .players
        .entry(player_id)
        .or_insert_with(|| Player::new(player_id, format!("player_{player_id}"), x, y));
    if owner != player_id {
        // M6: 检测跨势力占地(先读旧数据,避免 borrow 冲突)
        let old_faction_id = if owner != 0 {
            state.players.get(&owner).map(|p| p.faction_id).unwrap_or(0)
        } else {
            0
        };
        let new_faction_id = state
            .players
            .get(&player_id)
            .map(|p| p.faction_id)
            .unwrap_or(0);

        state.occupations.occupy(x, y, player_id);
        if let Some(player) = state.players.get_mut(&player_id) {
            player.occupied_tiles.push((x, y));
        }

        // M6: 更新势力 controlled_tiles 并记录 faction_occupy 事件
        if old_faction_id != new_faction_id && (old_faction_id != 0 || new_faction_id != 0) {
            // 减少旧势力 controlled_tiles
            if old_faction_id != 0 {
                if let Some(faction) = state.factions.get_mut(&old_faction_id) {
                    faction.controlled_tiles = faction.controlled_tiles.saturating_sub(1);
                }
            }
            // 增加新势力 controlled_tiles
            if new_faction_id != 0 {
                if let Some(faction) = state.factions.get_mut(&new_faction_id) {
                    faction.controlled_tiles += 1;
                }
            }
            tracing::info!(
                "faction_occupy: player {player_id} (faction {new_faction_id}) occupied tile ({x}, {y}) from faction {old_faction_id}"
            );
        }

        // 附录 A 步骤 3 期望的日志格式。
        tracing::info!("Player {player_id} occupied tile ({x}, {y})");
    }
    OccupyResult::Success
}

/// 城池占领判定结果(M7 §5.1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CityCaptureResult {
    /// 占领成功(城池未摧毁)
    Captured,
    /// 守军抵抗成功(攻击力不足)
    Defended,
    /// 已属于己方
    AlreadyOwned,
    /// 摧毁后占领(hp 降至 0)
    DestroyedAndCapped,
    /// 目标不是城池
    NotCity,
}

/// 城池占领判定(M7 §5.1):
/// 1. 目标必须是城池类型
/// 2. 己方城池 → AlreadyOwned
/// 3. hp=0 → 直接占领(无需消耗)
/// 4. 攻击力 > garrison * (1 + defense_bonus/100) → 占领成功
/// 5. 占领:hp -= attack_power;garrison -= attack_power/2
/// 6. hp ≤ 0:城池易主,hp 恢复为 max_hp 的 30%,守军清零
pub fn process_city_capture(
    entity: &mut Entity,
    faction_id: u16,
    attack_power: u32,
) -> CityCaptureResult {
    if !entity.kind.is_city() {
        return CityCaptureResult::NotCity;
    }

    let current_owner = entity.owner;
    if current_owner == faction_id {
        return CityCaptureResult::AlreadyOwned;
    }

    let hp = parse_u32(entity, "hp");
    let max_hp = parse_u32(entity, "max_hp");
    let garrison = parse_u32(entity, "garrison");
    let defense_bonus = parse_u32(entity, "defense_bonus");

    // hp=0 城池可直接占领(§10 禁令 5)
    if hp == 0 {
        transfer_ownership(entity, faction_id, max_hp);
        return CityCaptureResult::DestroyedAndCapped;
    }

    // 攻击力阈值: garrison * (100 + defense_bonus) / 100
    let defense_multiplier = 100u32.saturating_add(defense_bonus);
    let required_power = garrison.saturating_mul(defense_multiplier) / 100;

    if attack_power <= required_power {
        return CityCaptureResult::Defended;
    }

    // 占领成功:消耗耐久和守军
    let new_hp = hp.saturating_sub(attack_power);
    let new_garrison = garrison.saturating_sub(attack_power / 2);
    entity.props.insert("hp".into(), new_hp.to_string());
    entity
        .props
        .insert("garrison".into(), new_garrison.to_string());

    if new_hp == 0 {
        // 城池摧毁:易主,hp 恢复为 max_hp 的 30%,守军清零
        transfer_ownership(entity, faction_id, max_hp);
        CityCaptureResult::DestroyedAndCapped
    } else {
        // 占领但未摧毁:直接易主
        entity.owner = faction_id;
        CityCaptureResult::Captured
    }
}

fn transfer_ownership(entity: &mut Entity, new_owner: u16, max_hp: u32) {
    entity.owner = new_owner;
    let restored_hp = max_hp * 30 / 100;
    entity.props.insert("hp".into(), restored_hp.to_string());
    entity.props.insert("garrison".into(), "0".into());
}

fn parse_u32(entity: &Entity, key: &str) -> u32 {
    entity
        .props
        .get(key)
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_core::entity::EntityKind;
    use map_core::export::manifest::{Manifest, ManifestChunk};
    use map_core::gen::terrain::{is_walkable_terrain, TERRAIN_MOUNTAIN, TERRAIN_PLAIN};
    use map_core::{codec, Chunk, ChunkCoord, EntitiesFile, CHUNK_SIZE};
    use std::path::Path;

    /// 构造 64x64 单 chunk runtime 目录:
    /// (0,0) 平原,(1,0) 山(不可通行),(2,0) 河(可通行但禁占地)。
    /// (3,0) 海(不可通行),其余平原可通行。
    fn build_test_runtime(dir: &Path) -> ChunkCache {
        std::fs::create_dir_all(dir.join("chunks")).expect("mkdir");
        let mut chunk = Chunk::new(ChunkCoord { cx: 0, cy: 0 });
        // 默认平原:terrain=0,flags bit0=1 可通行。
        chunk
            .flags
            .fill(u8::from(is_walkable_terrain(TERRAIN_PLAIN)));
        let specials: [(u16, u16, u8); 3] = [
            (1, 0, TERRAIN_MOUNTAIN),
            (2, 0, TERRAIN_RIVER),
            (3, 0, TERRAIN_SEA),
        ];
        for (x, y, terrain) in specials {
            let idx = Chunk::tile_index(x, y);
            chunk.terrain[idx] = terrain;
            chunk.flags[idx] = u8::from(is_walkable_terrain(terrain));
        }
        std::fs::write(
            dir.join("chunks").join("c_0000_0000.bin"),
            codec::encode(&chunk).expect("encode"),
        )
        .expect("write chunk");
        let manifest = Manifest {
            format_version: 1,
            width: 64,
            height: 64,
            chunk_size: CHUNK_SIZE,
            chunks_x: 1,
            chunks_y: 1,
            chunks: vec![ManifestChunk {
                cx: 0,
                cy: 0,
                file: "c_0000_0000.bin".into(),
            }],
            generated_at: "test".into(),
            generator_seed: 0,
        };
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).expect("serialize manifest"),
        )
        .expect("write manifest");
        std::fs::write(
            dir.join("entities.json"),
            serde_json::to_vec(&EntitiesFile { entities: vec![] }).expect("serialize"),
        )
        .expect("write entities");
        ChunkCache::load(dir.to_str().expect("utf8 path")).expect("load test runtime")
    }

    fn setup() -> (tempfile::TempDir, ChunkCache, GameState) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = build_test_runtime(tmp.path());
        let state = GameState::new(1, 1);
        (tmp, cache, state)
    }

    /// §13 用例:可通行/不可通行判定。
    #[test]
    fn occupation_passability_check() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 0, 0),
            OccupyResult::Success,
            "平原可通行"
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 1, 0),
            OccupyResult::NotPassable,
            "山地 flags bit0=0"
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 3, 0),
            OccupyResult::NotPassable,
            "海 flags bit0=0"
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 2, 0),
            OccupyResult::NotPassable,
            "河可通行但规则 §2 禁止占地"
        );
        assert_eq!(state.occupations.occupied_count(), 1, "只成功占领 (0,0)");
    }

    /// §13 用例:重复占领(他人已占)返回错误。
    #[test]
    fn occupation_already_occupied() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 0, 0),
            OccupyResult::Success
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 2, 0, 0),
            OccupyResult::AlreadyOccupied(1),
            "一期不做争夺 他人已占拒绝"
        );
        assert_eq!(state.occupations.get_owner(0, 0), 1, "占领者不可变");
    }

    #[test]
    fn occupation_success_updates_state() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 10, 12),
            OccupyResult::Success
        );
        assert_eq!(state.occupations.get_owner(10, 12), 1);
        let player = state.players.get(&1).expect("player registered");
        assert_eq!(player.occupied_tiles, vec![(10, 12)]);
    }

    #[test]
    fn occupation_own_tile_is_idempotent() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 0, 0),
            OccupyResult::Success
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 0, 0),
            OccupyResult::Success
        );
        assert_eq!(state.players[&1].occupied_tiles.len(), 1, "不重复入列");
        assert_eq!(state.occupations.get_owner(0, 0), 1);
    }

    #[test]
    fn occupation_out_of_bounds() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 64, 0),
            OccupyResult::OutOfBounds
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 0, 64),
            OccupyResult::OutOfBounds
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, u16::MAX, u16::MAX),
            OccupyResult::OutOfBounds
        );
    }

    /// §8 规则 4:一期不校验占地距离——远处空地可直接占领。
    #[test]
    fn occupation_no_distance_check_phase1() {
        let (_tmp, cache, mut state) = setup();
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 63, 63),
            OccupyResult::Success
        );
    }

    /// 多 chunk 网格下的越界边界(2x1 chunk = 128x64)。
    #[test]
    fn occupation_bounds_follow_manifest() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // 复用单 chunk 构造器后无法扩网格;直接手写 2 chunk manifest。
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("chunks")).expect("mkdir");
        for cx in 0..2u16 {
            let mut chunk = Chunk::new(ChunkCoord { cx, cy: 0 });
            chunk.flags.fill(1);
            std::fs::write(
                dir.join("chunks").join(format!("c_{cx:04}_0000.bin")),
                codec::encode(&chunk).expect("encode"),
            )
            .expect("write");
        }
        let manifest = Manifest {
            format_version: 1,
            width: 128,
            height: 64,
            chunk_size: CHUNK_SIZE,
            chunks_x: 2,
            chunks_y: 1,
            chunks: (0..2u16)
                .map(|cx| ManifestChunk {
                    cx,
                    cy: 0,
                    file: format!("c_{cx:04}_0000.bin"),
                })
                .collect(),
            generated_at: "test".into(),
            generator_seed: 0,
        };
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).expect("serialize"),
        )
        .expect("write manifest");
        std::fs::write(
            dir.join("entities.json"),
            serde_json::to_vec(&EntitiesFile { entities: vec![] }).expect("serialize"),
        )
        .expect("write entities");
        let cache = ChunkCache::load(dir.to_str().expect("utf8")).expect("load");
        let mut state = GameState::new(cache.manifest().chunks_x, cache.manifest().chunks_y);
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 127, 63),
            OccupyResult::Success
        );
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 128, 0),
            OccupyResult::OutOfBounds
        );
    }

    /// M6: 跨势力占地更新 controlled_tiles。
    #[test]
    fn occupation_cross_faction_updates_controlled_tiles() {
        use map_core::FactionResources;
        use std::collections::HashMap;

        let (_tmp, cache, mut state) = setup();

        // 创建两个势力
        state.factions.insert(
            1,
            crate::state::faction::FactionState {
                id: 1,
                name: "魏".to_owned(),
                color: [52, 73, 134],
                resources: FactionResources::default(),
                ai_blueprint: map_core::AiBlueprint::None,
                diplomacy: HashMap::new(),
                players: vec![],
                controlled_tiles: 0,
            },
        );
        state.factions.insert(
            2,
            crate::state::faction::FactionState {
                id: 2,
                name: "吴".to_owned(),
                color: [180, 50, 50],
                resources: FactionResources::default(),
                ai_blueprint: map_core::AiBlueprint::None,
                diplomacy: HashMap::new(),
                players: vec![],
                controlled_tiles: 0,
            },
        );

        // 玩家 1 属于势力 1,先占地
        let p1 = Player {
            id: 1,
            name: "alice".to_owned(),
            faction_id: 1,
            x: 0,
            y: 0,
            occupied_tiles: vec![],
            connection_id: None,
            current_path: Default::default(),
            last_aoi_chunk: None,
            move_points: 0,
        };
        state.players.insert(1, p1);
        assert_eq!(
            process_occupy(&mut state, &cache, 1, 10, 10),
            OccupyResult::Success
        );
        assert_eq!(state.factions[&1].controlled_tiles, 1);

        // 玩家 2 属于势力 2,占领同一 tile(一期不允许,换一个)
        let p2 = Player {
            id: 2,
            name: "bob".to_owned(),
            faction_id: 2,
            x: 0,
            y: 0,
            occupied_tiles: vec![],
            connection_id: None,
            current_path: Default::default(),
            last_aoi_chunk: None,
            move_points: 0,
        };
        state.players.insert(2, p2);
        // 先占一个不同 tile
        assert_eq!(
            process_occupy(&mut state, &cache, 2, 11, 11),
            OccupyResult::Success
        );
        assert_eq!(state.factions[&2].controlled_tiles, 1);

        // 验证势力 1 的 controlled_tiles 未变
        assert_eq!(state.factions[&1].controlled_tiles, 1);
    }

    // === M7 城池占领测试 ===

    use std::collections::BTreeMap;

    fn make_city(kind: EntityKind, owner: u16) -> map_core::Entity {
        let mut entity = map_core::Entity {
            id: 100,
            kind,
            x: 20,
            y: 20,
            footprint: vec![(0, 0)],
            owner,
            props: BTreeMap::new(),
        };
        crate::systems::garrison::init_city_entity(&mut entity);
        entity
    }

    #[test]
    fn city_capture_basic() {
        // 攻击力足够时占领成功
        let mut city = make_city(EntityKind::County, 1);
        let result = process_city_capture(&mut city, 2, 200);
        assert_eq!(result, CityCaptureResult::Captured);
        assert_eq!(city.owner, 2);

        // 攻击力不足时被击退
        let mut city2 = make_city(EntityKind::County, 1);
        let result2 = process_city_capture(&mut city2, 2, 50);
        assert_eq!(result2, CityCaptureResult::Defended);
        assert_eq!(city2.owner, 1); // 未改变
    }

    #[test]
    fn city_capture_destroy() {
        // hp 降至 0 后城池易主,hp 恢复为 max_hp 的 30%
        let mut city = make_city(EntityKind::County, 1);
        // County: hp=1000, garrison=100, defense_bonus=10
        // 需要攻击力 > 100 * 110/100 = 110
        // 大攻击力足以摧毁
        let result = process_city_capture(&mut city, 2, 5000);
        assert_eq!(result, CityCaptureResult::DestroyedAndCapped);
        assert_eq!(city.owner, 2);
        assert_eq!(city.props.get("hp").unwrap(), "300"); // 1000 * 30%
        assert_eq!(city.props.get("garrison").unwrap(), "0");
    }

    #[test]
    fn city_capture_already_owned() {
        let mut city = make_city(EntityKind::Prefecture, 1);
        let result = process_city_capture(&mut city, 1, 9999);
        assert_eq!(result, CityCaptureResult::AlreadyOwned);
    }

    #[test]
    fn city_capture_hp_zero_direct() {
        // hp=0 城池可直接占领
        let mut city = make_city(EntityKind::County, 1);
        city.props.insert("hp".into(), "0".into());
        let result = process_city_capture(&mut city, 2, 0);
        assert_eq!(result, CityCaptureResult::DestroyedAndCapped);
        assert_eq!(city.owner, 2);
    }
}
