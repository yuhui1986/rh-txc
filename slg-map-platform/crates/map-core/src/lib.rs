//! map-core: 大地图平台核心库。
//!
////! M0 阶段交付:Chunk 数据模型与 format_version=1 二进制格式的完整实现
//! (编码 / 解码 / 文件读写)。规格见 docs/M0-详细设计.md。
pub mod chunk;
pub mod codec;
pub mod entity;
pub mod error;
pub mod event;
pub mod export;
pub mod faction;
pub mod format;
pub mod gen;
pub mod io;
pub mod move_cost;
pub mod validate;
pub mod victory;

#[cfg(feature = "wasm")]
pub mod wasm;

pub use chunk::{Chunk, ChunkCoord, CHUNK_SIZE, TILES_PER_CHUNK};
pub use codec::{decode, encode};
pub use entity::{EntitiesFile, Entity, EntityKind, Region, RegionsFile};
pub use error::FormatError;
pub use event::{EventAction, EventTrigger, EventsFile, GameEvent};
pub use faction::{
    AiBlueprint, DiplomacyEntry, DiplomacyStatus, Faction, FactionResources, FactionsFile,
};
pub use io::{chunk_file_name, parse_chunk_file_name, read_chunk, write_chunk};
pub use victory::{VictoryCondition, VictoryConfig, VictoryMode};
