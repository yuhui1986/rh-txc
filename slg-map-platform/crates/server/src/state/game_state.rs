//! 全局游戏状态(M5 详细设计 §6.1)。
use std::collections::HashMap;

use super::faction::FactionState;
use super::occupation::OccupationMap;
use super::player::Player;
use crate::ai::AIController;
use map_core::{AiBlueprint, Entity, GameEvent as EventConfig, VictoryConfig};

/// 全局游戏状态。
pub struct GameState {
    pub tick: u64,                            // 当前 tick 编号
    pub players: HashMap<u32, Player>,        // 在线玩家
    pub factions: HashMap<u16, FactionState>, // 势力(M6 新增)
    pub occupations: OccupationMap,           // 占地状态
    /// 势力领地(M7 §5.3:城池势力范围,owner=faction_id,与玩家 occupations 分离存储)。
    pub faction_territory: OccupationMap,
    pub entities: Vec<Entity>,              // 运行时实体列表(M7 城池占领)
    pub pending_commands: Vec<GameCommand>, // 本 tick 待处理命令
    /// M8: 胜利条件配置(来自 victory.json,可选)。
    pub victory_config: Option<VictoryConfig>,
    /// M8: 运行时事件追踪(来自 events.json)。
    pub events: Vec<TrackedEvent>,
    /// M8: 游戏结束信息(Some 后不再检查胜利条件,禁令 5)。
    pub game_over: Option<GameOverInfo>,
    /// M11: AI 控制器(faction_id → AI 控制器,无 AI 的势力不在 map 中)。
    pub ai_controllers: HashMap<u16, Box<dyn AIController>>,
}

/// 运行时事件追踪(M8 §6.1)。
pub struct TrackedEvent {
    pub config: EventConfig,
    /// 是否已触发过(once=true 事件触发后不再检查,禁令 3)。
    pub triggered: bool,
    /// 上次触发 tick。
    pub last_trigger_tick: u64,
}

/// 游戏结束信息(M8 §6.1)。
pub struct GameOverInfo {
    pub winner_faction_id: u16,
    /// 满足的条件描述(如 "OccupyLuoyang")。
    pub condition: String,
    pub tick: u64,
}

/// 客户端意图命令(网络层入口,Tick 处理器消费 §7.2)。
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
    /// M7: 攻击城池(判定走 systems::occupation::process_city_capture)。
    AttackCity {
        player_id: u32,
        x: u16,
        y: u16,
        attack_power: u32,
    },
}

impl GameState {
    /// 创建初始状态(无玩家、无占领、空命令队列)。
    pub fn new(chunks_x: u16, chunks_y: u16) -> Self {
        Self {
            tick: 0,
            players: HashMap::new(),
            factions: HashMap::new(),
            occupations: OccupationMap::new(chunks_x, chunks_y),
            faction_territory: OccupationMap::new(chunks_x, chunks_y),
            entities: Vec::new(),
            pending_commands: Vec::new(),
            victory_config: None,
            events: Vec::new(),
            game_over: None,
            ai_controllers: HashMap::new(),
        }
    }

    /// 从 ChunkCache seeding 运行时状态(审查报告问题 #1/#2 修复)。
    ///
    /// - factions:仅当当前为空时装载(v2 快照恢复的势力不被覆盖;
    ///   v1 快照与全新状态从 factions.json 装载)。装载后输出
    ///   "Loaded N factions"(M6 附录 A 步骤 4 期望日志)。
    /// - entities: v3 快照含实体;v1/v2 快照无实体,当前为空时从 entities.json 装载;
    ///   城池实体补默认属性(init_city_entity,已存在的 props 优先)。
    pub fn seed_from_cache(&mut self, cache: &super::chunk_cache::ChunkCache) {
        if self.factions.is_empty() {
            for spec in cache.factions() {
                self.factions.insert(spec.id, FactionState::from_spec(spec));
            }
        }
        println!("Loaded {} factions", self.factions.len());
        if self.entities.is_empty() {
            let mut entities = cache.entities().to_vec();
            for entity in &mut entities {
                crate::systems::garrison::init_city_entity(entity);
            }
            if !entities.is_empty() {
                tracing::info!(count = entities.len(), "loaded entities from entities.json");
            }
            self.entities = entities;
        }
        // M8: 装载胜利条件配置(victory.json,可选)。
        if self.victory_config.is_none() {
            self.victory_config = cache.victory().cloned();
        }
        if let Some(config) = &self.victory_config {
            println!(
                "Loaded victory config: {} conditions, mode {:?}",
                config.conditions.len(),
                config.mode
            );
        }
        // M8: 装载事件配置(events.json,可选)→ 运行时追踪结构。
        if self.events.is_empty() {
            self.events = cache
                .events()
                .iter()
                .map(|config| TrackedEvent {
                    config: config.clone(),
                    triggered: false,
                    last_trigger_tick: 0,
                })
                .collect();
        }
        println!("Loaded {} events", self.events.len());
        // M11: 从势力 ai_blueprint 创建 AI 控制器(仅为空时初始化)。
        if self.ai_controllers.is_empty() {
            for (faction_id, faction_state) in &self.factions {
                if let Some(controller) = create_ai_controller(faction_state.ai_blueprint) {
                    self.ai_controllers.insert(*faction_id, controller);
                }
            }
            if !self.ai_controllers.is_empty() {
                println!("Loaded {} AI controllers", self.ai_controllers.len());
            }
        }
    }
}

/// 根据 ai_blueprint 创建对应的 AI 控制器。
fn create_ai_controller(blueprint: AiBlueprint) -> Option<Box<dyn AIController>> {
    match blueprint {
        AiBlueprint::None => None,
        AiBlueprint::Aggressive => Some(Box::new(crate::ai::aggressive::AggressiveAI::default())),
        AiBlueprint::Builder => Some(Box::new(crate::ai::builder::BuilderAI::default())),
        AiBlueprint::Turtle => Some(Box::new(crate::ai::turtle::TurtleAI::default())),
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
        assert!(state.factions.is_empty());
        assert!(state.pending_commands.is_empty());
        assert_eq!(state.occupations.chunks_x(), 32);
        assert_eq!(state.occupations.chunks_y(), 24);
        assert_eq!(state.occupations.get_owner(0, 0), 0);
        assert!(state.victory_config.is_none());
        assert!(state.events.is_empty());
        assert!(state.game_over.is_none());
    }
}
