//! 占地系统(M5 详细设计 §8)。

use map_core::gen::terrain::{TERRAIN_RIVER, TERRAIN_SEA};

use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;
use crate::state::player::Player;

/// 占地判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OccupyResult {
    Success,
    NotPassable,
    AlreadyOccupied(u32), // 被谁占领
    OutOfBounds,
}

/// 占地判定(服务端权威,§8):
/// 1. 目标 tile 必须可通行。
///    注意:通行契约 bit0=1 可通行(map-core `apply_walk_flags` /
///    wasm path §4.2 / M4 客户端三处锁定)。M5 §8 原文 "flags bit0 == 0"
///    与该契约相反,按实际数据契约实现(裁决见 M5 任务执行记录 T0/T1 备注)。
/// 2. 目标 tile 不在河/海上(河 terrain=3 但 bit0=1 可通行,需单独拒绝)。
/// 3. 目标 tile 未被其他玩家占领(一期不做争夺);重占自己 tile 幂等成功。
/// 4. 一期不校验占地距离(简化规则);距离/邻接限制二期引入。
/// 5. 通过判定后,更新 OccupationMap 与 Player.occupied_tiles。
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
        return OccupyResult::AlreadyOccupied(owner);
    }
    // 命令均来自已注册连接(T3 Connect);此处兜底自动注册,原型容错。
    let player = state
        .players
        .entry(player_id)
        .or_insert_with(|| Player::new(player_id, format!("player_{player_id}"), x, y));
    if owner != player_id {
        state.occupations.occupy(x, y, player_id);
        player.occupied_tiles.push((x, y));
        // 附录 A 步骤 3 期望的日志格式。
        tracing::info!("Player {player_id} occupied tile ({x}, {y})");
    }
    OccupyResult::Success
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_core::export::manifest::{Manifest, ManifestChunk};
    use map_core::gen::terrain::{is_walkable_terrain, TERRAIN_MOUNTAIN, TERRAIN_PLAIN};
    use map_core::{codec, Chunk, ChunkCoord, EntitiesFile, CHUNK_SIZE};
    use std::path::Path;

    /// 构造 64x64 单 chunk runtime 目录:
    /// (0,0) 平原、(1,0) 山(不可通行)、(2,0) 河(可通行但禁占地)、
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
        let state = GameState::new(cache.manifest().chunks_x, cache.manifest().chunks_y);
        (tmp, cache, state)
    }

    /// §13 用例:不可通行 tile 拒绝占领(山/海 flags 阻挡 + 河规则 2)。
    #[test]
    fn occupation_not_passable() {
        let (_tmp, cache, mut state) = setup();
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
            "河可通行但规则 2 禁止占地"
        );
        assert_eq!(state.occupations.occupied_count(), 0);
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
            "一期不做争夺,他人已占拒绝"
        );
        assert_eq!(state.occupations.get_owner(0, 0), 1, "占领者不变");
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
}
