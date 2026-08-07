//! 占地状态(M5 详细设计 §6.3)。

use std::collections::HashMap;

use map_core::{CHUNK_SIZE, TILES_PER_CHUNK};

/// 占地状态:每个 tile 的占领者(0 = 无主)。
///
/// 全量内存驻留(禁令 3):运行时不查数据库,SQLite 只做快照(禁令 4)。
pub struct OccupationMap {
    /// 按 chunk 分组的占领数据。
    /// key = (cx, cy), value = [player_id; 4096](行主序,idx = ly*64+lx)。
    chunks: HashMap<(u16, u16), Vec<u32>>,
    chunks_x: u16,
    chunks_y: u16,
}

impl OccupationMap {
    /// 创建覆盖 `chunks_x * chunks_y` 个 chunk 的占领表(初始全 0)。
    pub fn new(chunks_x: u16, chunks_y: u16) -> Self {
        let mut chunks = HashMap::with_capacity(usize::from(chunks_x) * usize::from(chunks_y));
        for cy in 0..chunks_y {
            for cx in 0..chunks_x {
                chunks.insert((cx, cy), vec![0u32; TILES_PER_CHUNK]);
            }
        }
        Self {
            chunks,
            chunks_x,
            chunks_y,
        }
    }

    /// 获取 tile 的占领者;越界返回 0。
    pub fn get_owner(&self, x: u16, y: u16) -> u32 {
        let Some((chunk, idx)) = self.locate(x, y) else {
            return 0;
        };
        chunk[idx]
    }

    /// 占领 tile(返回旧占领者);越界不做修改并返回 0。
    pub fn occupy(&mut self, x: u16, y: u16, player_id: u32) -> u32 {
        let Some((chunk, idx)) = self.locate_mut(x, y) else {
            return 0;
        };
        let old = chunk[idx];
        chunk[idx] = player_id;
        old
    }

    /// 释放 tile;越界为无害空操作。
    pub fn release(&mut self, x: u16, y: u16) {
        if let Some((chunk, idx)) = self.locate_mut(x, y) {
            chunk[idx] = 0;
        }
    }

    /// 获取玩家已占领的 tile 列表(全表扫描,仅用于快照/同步等低频场景)。
    pub fn get_player_tiles(&self, player_id: u32) -> Vec<(u16, u16)> {
        let mut tiles = Vec::new();
        for (&(cx, cy), data) in &self.chunks {
            for (idx, &owner) in data.iter().enumerate() {
                if owner == player_id {
                    let lx = (idx % usize::from(CHUNK_SIZE)) as u16;
                    let ly = (idx / usize::from(CHUNK_SIZE)) as u16;
                    tiles.push((cx * CHUNK_SIZE + lx, cy * CHUNK_SIZE + ly));
                }
            }
        }
        tiles.sort_unstable();
        tiles
    }

    /// chunk 网格宽度。
    pub fn chunks_x(&self) -> u16 {
        self.chunks_x
    }

    /// chunk 网格高度。
    pub fn chunks_y(&self) -> u16 {
        self.chunks_y
    }

    /// 非零占领条目数(快照统计/调试)。
    pub fn occupied_count(&self) -> usize {
        self.chunks
            .values()
            .map(|data| data.iter().filter(|&&o| o != 0).count())
            .sum()
    }

    /// 全部非零占领条目 (x, y, owner),按 (x, y) 升序。
    ///
    /// 全表扫描,仅用于快照序列化等低频场景(禁令 7:只序列化非零项)。
    pub fn occupied_tiles(&self) -> Vec<(u16, u16, u32)> {
        let mut tiles = Vec::new();
        for (&(cx, cy), data) in &self.chunks {
            for (idx, &owner) in data.iter().enumerate() {
                if owner != 0 {
                    let lx = (idx % usize::from(CHUNK_SIZE)) as u16;
                    let ly = (idx / usize::from(CHUNK_SIZE)) as u16;
                    tiles.push((cx * CHUNK_SIZE + lx, cy * CHUNK_SIZE + ly, owner));
                }
            }
        }
        tiles.sort_unstable();
        tiles
    }

    /// tile 坐标 → (chunk 数据, chunk 内下标);越界返回 None。
    fn locate(&self, x: u16, y: u16) -> Option<(&Vec<u32>, usize)> {
        let (cx, cy, idx) = self.tile_parts(x, y)?;
        self.chunks.get(&(cx, cy)).map(|c| (c, idx))
    }

    /// tile 坐标 → (chunk 可变数据, chunk 内下标);越界返回 None。
    fn locate_mut(&mut self, x: u16, y: u16) -> Option<(&mut Vec<u32>, usize)> {
        let (cx, cy, idx) = self.tile_parts(x, y)?;
        self.chunks.get_mut(&(cx, cy)).map(|c| (c, idx))
    }

    /// 拆分 tile 坐标;超出 chunk 网格返回 None。
    fn tile_parts(&self, x: u16, y: u16) -> Option<(u16, u16, usize)> {
        let cx = x / CHUNK_SIZE;
        let cy = y / CHUNK_SIZE;
        if cx >= self.chunks_x || cy >= self.chunks_y {
            return None;
        }
        let idx =
            usize::from(y % CHUNK_SIZE) * usize::from(CHUNK_SIZE) + usize::from(x % CHUNK_SIZE);
        Some((cx, cy, idx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §13 用例:占领/释放正确。
    #[test]
    fn occupation_occupy_release() {
        let mut occ = OccupationMap::new(2, 2);
        assert_eq!(occ.get_owner(5, 7), 0);
        assert_eq!(occ.occupy(5, 7, 1), 0, "空地占领返回旧主 0");
        assert_eq!(occ.get_owner(5, 7), 1);
        assert_eq!(occ.occupy(5, 7, 2), 1, "争夺占领返回旧主 1");
        assert_eq!(occ.get_owner(5, 7), 2);
        occ.release(5, 7);
        assert_eq!(occ.get_owner(5, 7), 0);
        assert_eq!(occ.occupied_count(), 0);
    }

    #[test]
    fn out_of_range_is_noop() {
        let mut occ = OccupationMap::new(1, 1);
        assert_eq!(occ.get_owner(64, 0), 0, "超出 chunk 网格视为无主");
        assert_eq!(occ.occupy(64, 0, 1), 0);
        assert_eq!(occ.get_owner(64, 0), 0);
        occ.release(64, 0); // 无害
        assert_eq!(occ.get_owner(0, 0), 0);
    }

    #[test]
    fn player_tiles_lists_all_owned() {
        let mut occ = OccupationMap::new(2, 1);
        occ.occupy(0, 0, 1);
        occ.occupy(63, 63, 1);
        occ.occupy(64, 0, 1); // 第二个 chunk
        occ.occupy(1, 1, 2);
        assert_eq!(occ.get_player_tiles(1), vec![(0, 0), (63, 63), (64, 0)]);
        assert_eq!(occ.get_player_tiles(2), vec![(1, 1)]);
        assert_eq!(occ.get_player_tiles(3), vec![]);
        assert_eq!(occ.occupied_count(), 4);
    }

    #[test]
    fn occupied_tiles_lists_nonzero_sorted() {
        let mut occ = OccupationMap::new(2, 1);
        occ.occupy(64, 0, 2);
        occ.occupy(0, 0, 1);
        occ.occupy(1, 1, 1);
        assert_eq!(occ.occupied_tiles(), vec![(0, 0, 1), (1, 1, 1), (64, 0, 2)]);
        assert!(OccupationMap::new(1, 1).occupied_tiles().is_empty());
    }
}
