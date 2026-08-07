//! 全局游戏状态(M5 详细设计 §6.1)。

use std::collections::HashMap;

use super::occupation::OccupationMap;
use super::player::Player;

/// 全局游戏状态。
pub struct GameState {
    pub tick: u64,                          // 当前 tick 编号
    pub players: HashMap<u32, Player>,      // 在线玩家
    pub occupations: OccupationMap,         // 占地状态
    pub pending_commands: Vec<GameCommand>, // 本 tick 待处理命令
}

/// 客户端意图命令(网络层入队,Tick 处理器消费,§7.2)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameCommand {
    Occupy {
        player_id: u32,
        x: u16,
        y: u16,
    },
    Move {
        player_id: u32,
        target_x: u16,
        target_y: u16,
    },
}

impl GameState {
    /// 创建初始状态:无玩家、无占领、空命令队列。
    pub fn new(chunks_x: u16, chunks_y: u16) -> Self {
        Self {
            tick: 0,
            players: HashMap::new(),
            occupations: OccupationMap::new(chunks_x, chunks_y),
            pending_commands: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_state_is_empty() {
        let state = GameState::new(32, 24);
        assert_eq!(state.tick, 0);
        assert!(state.players.is_empty());
        assert!(state.pending_commands.is_empty());
        assert_eq!(state.occupations.chunks_x(), 32);
        assert_eq!(state.occupations.chunks_y(), 24);
        assert_eq!(state.occupations.get_owner(0, 0), 0);
    }
}
