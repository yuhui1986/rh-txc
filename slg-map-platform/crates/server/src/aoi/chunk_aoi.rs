//! 基于 chunk 的 AOI(M5 详细设计 §12)。

/// 基于 chunk 的 AOI。
///
/// 玩家的 AOI = 以玩家所在 chunk 为中心、半径 `aoi_radius_chunks`
/// (§4,默认 2)的方形区域。玩家移动到新 chunk 时更新 AOI,
/// 推送新增可见 chunk 的 ChunkData + EntityData(§7.2 步骤 2)。
///
/// get_visible_chunks 返回非负约束的网格坐标;超出地图边界的 chunk
/// 本结构无法感知(§12 签名不含地图尺寸),由推送方按 ChunkCache
/// 查询结果跳过。
pub struct ChunkAOI {
    radius: u16,
}

impl ChunkAOI {
    /// 创建 AOI(半径单位:chunk)。
    pub fn new(radius: u16) -> Self {
        Self { radius }
    }

    /// AOI 半径(chunk 数)。
    pub fn radius(&self) -> u16 {
        self.radius
    }

    /// 获取玩家可见的 chunk 列表(行主序;负坐标夹取为 0)。
    pub fn get_visible_chunks(&self, player_cx: u16, player_cy: u16) -> Vec<(u16, u16)> {
        let r = i32::from(self.radius);
        let cx = i32::from(player_cx);
        let cy = i32::from(player_cy);
        let side = 2 * usize::from(self.radius) + 1;
        let mut out = Vec::with_capacity(side * side);
        for y in (cy - r).max(0)..=(cy + r) {
            for x in (cx - r).max(0)..=(cx + r) {
                out.push((x as u16, y as u16));
            }
        }
        out
    }

    /// 检查玩家是否需要更新 AOI(移动到了新 chunk)。
    pub fn needs_update(&self, old_cx: u16, old_cy: u16, new_cx: u16, new_cy: u16) -> bool {
        old_cx != new_cx || old_cy != new_cy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §13 用例(aoi_visible_chunks):可见 chunk 列表正确。
    #[test]
    fn aoi_visible_chunks() {
        let aoi = ChunkAOI::new(2);
        let vis = aoi.get_visible_chunks(10, 8);
        assert_eq!(vis.len(), 25, "半径 2 → 5x5");
        assert_eq!(vis[0], (8, 6), "行主序起点");
        assert_eq!(vis[24], (12, 10));
        assert!(vis.contains(&(10, 8)), "含中心 chunk");
    }

    #[test]
    fn visible_chunks_clamps_negative() {
        let aoi = ChunkAOI::new(2);
        let vis = aoi.get_visible_chunks(0, 0);
        assert_eq!(vis.len(), 9, "地图角落夹取为 3x3");
        assert_eq!(vis[0], (0, 0));
        assert_eq!(vis[8], (2, 2));
    }

    #[test]
    fn needs_update_only_on_chunk_change() {
        let aoi = ChunkAOI::new(2);
        assert!(!aoi.needs_update(1, 1, 1, 1));
        assert!(aoi.needs_update(1, 1, 2, 1));
        assert!(aoi.needs_update(1, 1, 1, 2));
    }

    #[test]
    fn radius_zero_is_single_chunk() {
        let aoi = ChunkAOI::new(0);
        assert_eq!(aoi.get_visible_chunks(5, 5), vec![(5, 5)]);
        assert_eq!(aoi.radius(), 0);
    }
}
