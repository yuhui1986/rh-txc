//! Entity / Region 规范类型(M3 §4.6)。
//!
//! 生成、校验、导出、M2 TS 侧共享的单一事实来源;一期 JSON 定型(禁令 6),
//! CI 往返测试防漂移(§8.1 entity_json_round_trip)。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 实体种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    MainCity,
    SubCity,
    NpcCity,
    Pass,
    Ferry,
    Bandit,
    Resource,
    Spawn,
}

/// 实体。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entity {
    pub id: u32,
    pub kind: EntityKind,
    /// anchor 坐标(地图格子坐标)
    pub x: u16,
    pub y: u16,
    /// 占地相对偏移,含 (0,0);anchor + offset = 实际占地格子
    pub footprint: Vec<(i8, i8)>,
    /// 初始归属/种子配置,0 = 无
    pub owner: u16,
    /// 扩展属性;BTreeMap 保证确定性序列化顺序
    pub props: BTreeMap<String, String>,
}

/// 区划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub id: u16,
    pub name: String,
    pub level: u8,
    pub center: (u16, u16),
    pub neighbors: Vec<u16>,
    pub strategic_points: Vec<(u16, u16)>,
}

/// entities.json 根对象(§6.3)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitiesFile {
    pub entities: Vec<Entity>,
}

/// regions.json 根对象(§6.4)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionsFile {
    pub regions: Vec<Region>,
}
