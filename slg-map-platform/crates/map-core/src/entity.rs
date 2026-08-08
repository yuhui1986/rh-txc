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
    // 新增:城池等级
    County,       // 县城(最小城池,1x1)
    Prefecture,   // 郡城(2x2)
    StateCapital, // 州府(3x3)
    Luoyang,      // 洛阳(特殊,3x3,全图唯一)
}
impl EntityKind {
    /// 是否是城池类型（含已有城池类与新增城池等级）。
    pub fn is_city(&self) -> bool {
        matches!(
            self,
            Self::MainCity
                | Self::SubCity
                | Self::NpcCity
                | Self::County
                | Self::Prefecture
                | Self::StateCapital
                | Self::Luoyang
        )
    }

    /// 城池默认属性（非城池类型返回空）。
    pub fn default_city_props(&self) -> BTreeMap<String, String> {
        match self {
            Self::County => BTreeMap::from([
                ("max_hp".into(), "1000".into()),
                ("hp".into(), "1000".into()),
                ("garrison".into(), "100".into()),
                ("defense_bonus".into(), "10".into()),
                ("garrison_regen".into(), "5".into()),
            ]),
            Self::Prefecture => BTreeMap::from([
                ("max_hp".into(), "3000".into()),
                ("hp".into(), "3000".into()),
                ("garrison".into(), "500".into()),
                ("defense_bonus".into(), "20".into()),
                ("garrison_regen".into(), "10".into()),
            ]),
            Self::StateCapital => BTreeMap::from([
                ("max_hp".into(), "5000".into()),
                ("hp".into(), "5000".into()),
                ("garrison".into(), "1000".into()),
                ("defense_bonus".into(), "30".into()),
                ("garrison_regen".into(), "20".into()),
            ]),
            Self::Luoyang => BTreeMap::from([
                ("max_hp".into(), "10000".into()),
                ("hp".into(), "10000".into()),
                ("garrison".into(), "2000".into()),
                ("defense_bonus".into(), "50".into()),
                ("garrison_regen".into(), "50".into()),
            ]),
            _ => BTreeMap::new(),
        }
    }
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
    /// 初始归属势力 ID (faction_id),0 = 无主(M6 §4.1)。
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
