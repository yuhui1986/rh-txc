//! 玩家状态(M5 详细设计 §6.2)。
use std::collections::VecDeque;

/// 玩家状态。
///
/// 相对 §6.2 增加 `current_path` 字段:§9 要求"路径存入 Player
/// (每 tick 移动一步)",结构体需要承载行军路径。
/// M6 新增 `faction_id` 字段:所属势力(0 = 无势力)。
pub struct Player {
    pub id: u32,
    pub name: String,
    pub faction_id: u16, // M6: 所属势力(0 = 无势力)
    pub x: u16,          // 当前位置
    pub y: u16,
    pub occupied_tiles: Vec<(u16, u16)>, // 已占领的 tile
    pub connection_id: Option<u64>,
    /// 剩余行军路径(§9):命令提交时 A* 计算一次,
    /// 之后每 tick 前进一步(tick_handlers::advance_movements)。
    pub current_path: VecDeque<(u16, u16)>,
    /// M9: 移速点数积累(tick 恢复 base_speed,移动消耗 move_cost)。
    pub move_points: u16,
    /// AOI 锚点:上一次推送 AOI 时所在 chunk(§12,T5)。
    /// None = 未锚定(新玩家/快照恢复玩家),Connect 时锚定;
    /// 瞬态状态,不入快照(同 connection_id)。
    pub last_aoi_chunk: Option<(u16, u16)>,
}

impl Player {
    /// 创建玩家(初始位置由调用方指定,如出生点/占地位置)。
    pub fn new(id: u32, name: impl Into<String>, x: u16, y: u16) -> Self {
        Self {
            id,
            name: name.into(),
            faction_id: 0,
            x,
            y,
            occupied_tiles: Vec::new(),
            connection_id: None,
            current_path: VecDeque::new(),
            last_aoi_chunk: None,
            move_points: 0,
        }
    }

    /// 是否正在行军。
    pub fn is_moving(&self) -> bool {
        !self.current_path.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_player_defaults() {
        let p = Player::new(7, "alice", 10, 20);
        assert_eq!(p.id, 7);
        assert_eq!(p.name, "alice");
        assert_eq!(p.faction_id, 0, "默认无势力");
        assert_eq!((p.x, p.y), (10, 20));
        assert!(p.occupied_tiles.is_empty());
        assert!(p.connection_id.is_none());
        assert!(!p.is_moving());
        assert!(p.last_aoi_chunk.is_none());
    }
}
