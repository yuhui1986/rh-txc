//! 行军系统骨架(M5 详细设计 §9)。
//!
//! 一期简化:
//! - 行军速度固定 1 格/tick(1Hz),横穿全图(2048 格)约 33 分钟,为已知简化;
//!   速度/地形修正二期引入
//! - 不考虑碰撞(多个玩家可重叠)
//! - 不考虑地形对速度的影响
//!
//! 寻路复用 map-core A*(wasm::find_path_region,纯 Rust 核心):
//! 区域局部 flags 方案,搜索区域 = 起终点包围盒 ± 8 chunk(clamp 到地图),
//! 与 M4 客户端 PathFinder 同一契约(§4.2/§4.2.1)。
//! 禁令 9:路径在命令提交时计算一次,不得每 tick 重算。

use std::collections::VecDeque;

use map_core::wasm::find_path_region;
use map_core::CHUNK_SIZE;

use crate::state::chunk_cache::ChunkCache;
use crate::state::game_state::GameState;

/// 行军结果。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum MoveResult {
    PathFound(Vec<(u16, u16)>),
    NoPath,
    AlreadyMoving,
}

/// 搜索区域外扩半径(chunk 数),同 M4 客户端 REGION_PAD_CHUNKS。
const REGION_PAD_CHUNKS: u16 = 8;

/// 行军命令处理(服务端权威):
/// 1. 校验目标合法(图内、可通行);
/// 2. A* 计算路径(区域局部 flags,一次);
/// 3. 路径存入 Player.current_path(每 tick 移动一步,advance 在 tick 处理器)。
pub fn process_move(
    state: &mut GameState,
    chunk_cache: &ChunkCache,
    player_id: u32,
    target_x: u16,
    target_y: u16,
) -> MoveResult {
    let manifest = chunk_cache.manifest();
    if target_x >= manifest.width || target_y >= manifest.height {
        return MoveResult::NoPath;
    }
    let Some(player) = state.players.get(&player_id) else {
        tracing::warn!("Move command from unknown player {player_id}");
        return MoveResult::NoPath;
    };
    if player.is_moving() {
        return MoveResult::AlreadyMoving;
    }
    if chunk_cache.get_flags(target_x, target_y) & 0x01 == 0 {
        return MoveResult::NoPath;
    }
    let (start_x, start_y) = (player.x, player.y);
    let (rx, ry, rw, rh) = compute_search_region(
        start_x,
        start_y,
        target_x,
        target_y,
        manifest.width,
        manifest.height,
    );
    let flags = build_region_flags(chunk_cache, rx, ry, rw, rh);
    match find_path_region(
        rx,
        ry,
        rw,
        rh,
        &flags,
        start_x,
        start_y,
        target_x,
        target_y,
        &[],
        &[],
    ) {
        Ok(flat) => {
            // flat = [x0,y0,x1,y1,...] 含起点;存储/返回去掉起点的步进序列。
            let steps: Vec<(u16, u16)> =
                flat.chunks_exact(2).map(|p| (p[0], p[1])).skip(1).collect();
            if let Some(player) = state.players.get_mut(&player_id) {
                player.current_path = VecDeque::from(steps.clone());
            }
            // 附录 A 步骤 4 期望的日志格式。
            tracing::info!("Player {player_id} moving to ({target_x}, {target_y})");
            MoveResult::PathFound(steps)
        }
        Err(e) => {
            tracing::debug!("pathfinding failed for player {player_id}: {e}");
            MoveResult::NoPath
        }
    }
}

/// 计算搜索区域(§4.2.1,同 M4 computeSearchRegion):
/// 起终点包围盒 ± 8 chunk,clamp 到地图范围;返回 (x, y, w, h) 半开矩形。
fn compute_search_region(
    start_x: u16,
    start_y: u16,
    end_x: u16,
    end_y: u16,
    map_w: u16,
    map_h: u16,
) -> (u16, u16, u16, u16) {
    let pad = REGION_PAD_CHUNKS * CHUNK_SIZE;
    let x0 = start_x.min(end_x).saturating_sub(pad);
    let y0 = start_y.min(end_y).saturating_sub(pad);
    let x1 = start_x.max(end_x).saturating_add(pad + 1).min(map_w);
    let y1 = start_y.max(end_y).saturating_add(pad + 1).min(map_h);
    (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
}

/// 拼区域通行 flags(行主序,bit0=1 可通行,§4.2),同 M4 buildRegionFlags。
fn build_region_flags(cache: &ChunkCache, rx: u16, ry: u16, rw: u16, rh: u16) -> Vec<u8> {
    let mut flags = vec![0u8; usize::from(rw) * usize::from(rh)];
    for dy in 0..rh {
        for dx in 0..rw {
            flags[usize::from(dy) * usize::from(rw) + usize::from(dx)] =
                cache.get_flags(rx + dx, ry + dy) & 0x01;
        }
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::game_state::GameState;
    use crate::state::player::Player;
    use crate::testutil::{build_runtime, terrain_tile};
    use map_core::gen::terrain::TERRAIN_MOUNTAIN;

    fn setup(
        chunks_x: u16,
        overrides: &[crate::testutil::TileOverride],
    ) -> (tempfile::TempDir, ChunkCache, GameState) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache = build_runtime(tmp.path(), chunks_x, 1, overrides);
        let state = GameState::new(cache.manifest().chunks_x, cache.manifest().chunks_y);
        (tmp, cache, state)
    }

    #[test]
    fn move_finds_path_and_stores_steps() {
        let (_tmp, cache, mut state) = setup(1, &[]);
        state.players.insert(1, Player::new(1, "p1", 0, 0));
        match process_move(&mut state, &cache, 1, 10, 0) {
            MoveResult::PathFound(steps) => {
                assert_eq!(steps.last().copied(), Some((10, 0)));
                assert!(!steps.contains(&(0, 0)), "不含起点");
            }
            other => panic!("expected PathFound, got {other:?}"),
        }
        assert_eq!(state.players[&1].current_path.len(), 10, "直线 10 格路径");
    }

    #[test]
    fn move_already_moving_rejected() {
        let (_tmp, cache, mut state) = setup(1, &[]);
        state.players.insert(1, Player::new(1, "p1", 0, 0));
        assert!(matches!(
            process_move(&mut state, &cache, 1, 5, 0),
            MoveResult::PathFound(_)
        ));
        assert_eq!(
            process_move(&mut state, &cache, 1, 8, 0),
            MoveResult::AlreadyMoving
        );
    }

    #[test]
    fn move_blocked_target_rejected() {
        let (_tmp, cache, mut state) = setup(1, &[terrain_tile(5, 0, TERRAIN_MOUNTAIN)]);
        state.players.insert(1, Player::new(1, "p1", 0, 0));
        assert_eq!(
            process_move(&mut state, &cache, 1, 5, 0),
            MoveResult::NoPath
        );
        assert_eq!(
            process_move(&mut state, &cache, 1, 64, 0),
            MoveResult::NoPath,
            "越界目标"
        );
    }

    #[test]
    fn move_unknown_player_rejected() {
        let (_tmp, cache, mut state) = setup(1, &[]);
        assert_eq!(
            process_move(&mut state, &cache, 99, 5, 0),
            MoveResult::NoPath
        );
    }

    #[test]
    fn move_same_tile_is_empty_path() {
        let (_tmp, cache, mut state) = setup(1, &[]);
        state.players.insert(1, Player::new(1, "p1", 3, 3));
        match process_move(&mut state, &cache, 1, 3, 3) {
            MoveResult::PathFound(steps) => assert!(steps.is_empty()),
            other => panic!("expected PathFound(empty), got {other:?}"),
        }
    }

    #[test]
    fn move_routes_around_mountain() {
        // 山墙 (5,0)..(5,2),留 (5,3) 缺口:路径必须绕行。
        let wall: Vec<crate::testutil::TileOverride> = (0..3u16)
            .map(|y| terrain_tile(5, y, TERRAIN_MOUNTAIN))
            .collect();
        let (_tmp, cache, mut state) = setup(1, &wall);
        state.players.insert(1, Player::new(1, "p1", 0, 1));
        match process_move(&mut state, &cache, 1, 9, 1) {
            MoveResult::PathFound(steps) => {
                assert_eq!(steps.last().copied(), Some((9, 1)));
                assert!(
                    !steps.contains(&(5, 0))
                        && !steps.contains(&(5, 1))
                        && !steps.contains(&(5, 2)),
                    "路径不得穿山"
                );
            }
            other => panic!("expected PathFound, got {other:?}"),
        }
    }

    #[test]
    fn move_isolated_target_no_path() {
        // 用山把目标四邻封死。
        let seal: Vec<crate::testutil::TileOverride> = [(9, 8), (9, 10), (8, 9), (10, 9)]
            .iter()
            .map(|&(x, y)| terrain_tile(x, y, TERRAIN_MOUNTAIN))
            .collect();
        let (_tmp, cache, mut state) = setup(1, &seal);
        state.players.insert(1, Player::new(1, "p1", 0, 0));
        assert_eq!(
            process_move(&mut state, &cache, 1, 9, 9),
            MoveResult::NoPath
        );
    }

    #[test]
    fn search_region_clamped_to_map() {
        // 64x64 地图:±8chunk 外扩远超地图,区域被 clamp 成全图。
        let (x, y, w, h) = compute_search_region(0, 0, 10, 10, 64, 64);
        assert_eq!((x, y), (0, 0), "负方向 clamp 到 0");
        assert_eq!((w, h), (64, 64), "正方向 clamp 到地图尺寸");
        // 大地图:区域 = bbox ± pad,不触边。
        let pad = REGION_PAD_CHUNKS * CHUNK_SIZE;
        let (x, y, w, h) = compute_search_region(1000, 800, 1010, 810, 2048, 1536);
        assert_eq!((x, y), (1000 - pad, 800 - pad));
        assert_eq!((w, h), (10 + 2 * pad + 1, 10 + 2 * pad + 1));
    }
}
