//! chunk ??????(M5 ???? ?5)?
//!
//! ???? runtime/ ????????(M3 ??????):
//! - `manifest.json` ? ?????(???chunk ??)
//! - `chunks/*.bin` ? chunk ???(16B header + zstd ?? payload)
//! - `entities.json` ? ????(JSON,? map-core Entity ? schema)
//!
//! `entities` ??? Entity ? map-core ????
//! (crates/map-core/src/entity.rs, M3 ??):
//!   Entity { id: u32, kind: EntityKind, x: u16, y: u16,
//!            footprint: Vec<(i8,i8)>, owner: u16, props: BTreeMap<String,String> }
//! ?? `owner` ??????/????(0=?);
//! **?????????(OccupationMap ?)??,Entity.owner ?????**
//! (?? ?4.5/?7)?
//!
//! ChunkCache ??(?? 2):???????????

use std::collections::HashMap;
use std::path::Path;

use map_core::export::manifest::Manifest;
use map_core::{
    codec, Chunk, EntitiesFile, Entity, EventsFile, Faction, VictoryConfig, CHUNK_SIZE,
};

use crate::error::ServerError;

/// chunk ??????(??,?????)?
pub struct ChunkCache {
    /// ???? chunk ??,?? flags/terrain ???
    chunks: HashMap<(u16, u16), Box<Chunk>>,
    /// chunk ??????(16B header + zstd payload)?
    /// ?10.4:ChunkData ???????????,??????
    chunk_bytes: HashMap<(u16, u16), Vec<u8>>,
    /// ? entities.json ?????????(map-core Entity)?
    entities: Vec<Entity>,
    factions: Vec<Faction>,
    victory: Option<VictoryConfig>,
    events: EventsFile,
    /// ? manifest.json ???????????
    manifest: Manifest,
}

impl ChunkCache {
    /// ? runtime/ ?????? chunk ????
    pub fn load(runtime_dir: &str) -> Result<Self, ServerError> {
        let dir = Path::new(runtime_dir);
        let manifest: Manifest = read_json(&dir.join("manifest.json"))?;
        let entities_file: EntitiesFile = read_json(&dir.join("entities.json"))?;

        let mut chunks = HashMap::with_capacity(manifest.chunks.len());
        let mut chunk_bytes = HashMap::with_capacity(manifest.chunks.len());
        for entry in &manifest.chunks {
            let path = dir.join("chunks").join(&entry.file);
            let bytes = std::fs::read(&path).map_err(|e| {
                ServerError::MapLoadError(format!("read chunk file {}: {e}", path.display()))
            })?;
            let chunk = codec::decode(&bytes).map_err(|e| {
                ServerError::MapLoadError(format!("decode chunk file {}: {e}", path.display()))
            })?;
            if chunk.coord.cx != entry.cx || chunk.coord.cy != entry.cy {
                return Err(ServerError::MapLoadError(format!(
                    "chunk coord mismatch in {}: header=({}, {}), manifest=({}, {})",
                    path.display(),
                    chunk.coord.cx,
                    chunk.coord.cy,
                    entry.cx,
                    entry.cy
                )));
            }
            chunks.insert((entry.cx, entry.cy), chunk);
            chunk_bytes.insert((entry.cx, entry.cy), bytes);
        }

        let factions_path = dir.join("factions.json");
        let factions: Vec<Faction> = if factions_path.exists() {
            let f: map_core::FactionsFile = read_json(&factions_path)?;
            f.factions
        } else {
            Vec::new()
        };
        let victory: Option<VictoryConfig> = {
            let vp = dir.join("victory.json");
            if vp.exists() {
                Some(read_json(&vp)?)
            } else {
                None
            }
        };
        let events: EventsFile = {
            let ep = dir.join("events.json");
            if ep.exists() {
                read_json(&ep)?
            } else {
                EventsFile { events: Vec::new() }
            }
        };

        Ok(Self {
            chunks,
            chunk_bytes,
            entities: entities_file.entities,
            factions,
            victory,
            events,
            manifest,
        })
    }

    /// ?? chunk?
    pub fn get_chunk(&self, cx: u16, cy: u16) -> Option<&Chunk> {
        self.chunks.get(&(cx, cy)).map(|c| c.as_ref())
    }

    /// ?? chunk ??????(?? ChunkData ????,????)?
    pub fn get_chunk_bytes(&self, cx: u16, cy: u16) -> Option<&[u8]> {
        self.chunk_bytes.get(&(cx, cy)).map(Vec::as_slice)
    }

    /// ???? chunk ????????(? anchor/footprint ??,?10.4)?
    ///
    /// ??? anchor(x,y) ??? footprint ??(anchor + offset)??
    /// chunk ??????????? chunk?
    pub fn get_entities_in_chunk(&self, cx: u16, cy: u16) -> Vec<&Entity> {
        let x0 = i32::from(cx) * i32::from(CHUNK_SIZE);
        let y0 = i32::from(cy) * i32::from(CHUNK_SIZE);
        let x1 = x0 + i32::from(CHUNK_SIZE) - 1;
        let y1 = y0 + i32::from(CHUNK_SIZE) - 1;
        self.entities
            .iter()
            .filter(|e| entity_intersects_rect(e, x0, y0, x1, y1))
            .collect()
    }

    /// ?? tile ? flags(????/????;bit0=1 ???,
    /// map-core/M4 ????,? gen::apply_walk_flags ? wasm path ?4.2)?
    ///
    /// ??????? chunk ?? `0x00`(bit0=0,????),
    /// ????/????????????????
    pub fn get_flags(&self, x: u16, y: u16) -> u8 {
        self.tile_field(x, y, |c, i| c.flags[i]).unwrap_or(0x00)
    }

    /// ?? tile ? terrain;???? 0?
    pub fn get_terrain(&self, x: u16, y: u16) -> u8 {
        self.tile_field(x, y, |c, i| c.terrain[i]).unwrap_or(0)
    }

    /// ?????(manifest.json)?
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// ????(entities.json)?
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// ??? chunk ???
    ///
    /// M6: factions.json
    pub fn factions(&self) -> &[Faction] {
        &self.factions
    }

    /// M8: victory.json
    pub fn victory(&self) -> Option<&VictoryConfig> {
        self.victory.as_ref()
    }

    /// M8: events.json
    pub fn events(&self) -> &[map_core::GameEvent] {
        &self.events.events
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// ?? tile ???:?? chunk ? chunk ???????
    fn tile_field<T>(&self, x: u16, y: u16, f: impl Fn(&Chunk, usize) -> T) -> Option<T> {
        let cx = x / CHUNK_SIZE;
        let cy = y / CHUNK_SIZE;
        let chunk = self.chunks.get(&(cx, cy))?;
        let idx = Chunk::tile_index(x % CHUNK_SIZE, y % CHUNK_SIZE);
        Some(f(chunk, idx))
    }

    // ====== 测试辅助(M11 T0) ======

    /// 创建空的 ChunkCache 供单元测试使用(不加载真实地图文件)。
    #[cfg(test)]
    pub(crate) fn empty_for_test() -> Self {
        use map_core::export::manifest::{Manifest, ManifestChunk};

        Self {
            chunks: HashMap::new(),
            chunk_bytes: HashMap::new(),
            entities: Vec::new(),
            factions: Vec::new(),
            victory: None,
            events: EventsFile { events: Vec::new() },
            manifest: Manifest {
                format_version: 1,
                width: 0,
                height: 0,
                chunk_size: 64,
                chunks_x: 0,
                chunks_y: 0,
                chunks: Vec::<ManifestChunk>::new(),
                generated_at: String::new(),
                generator_seed: 0,
            },
        }
    }

    /// 向测试用 ChunkCache 追加实体。
    #[cfg(test)]
    pub(crate) fn push_entity_for_test(&mut self, entity: Entity) {
        self.entities.push(entity);
    }
}
/// ? JSON ???????;IO/?????????????(??????)?
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ServerError> {
    let bytes = std::fs::read(path)
        .map_err(|e| ServerError::MapLoadError(format!("read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ServerError::MapLoadError(format!("parse {}: {e}", path.display())))
}

/// ???????????:anchor ??? footprint ????????
/// ?? i32 ?????????????
fn entity_intersects_rect(e: &Entity, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    let in_rect = |px: i32, py: i32| px >= x0 && px <= x1 && py >= y0 && py <= y1;
    if in_rect(i32::from(e.x), i32::from(e.y)) {
        return true;
    }
    e.footprint.iter().any(|(dx, dy)| {
        in_rect(
            i32::from(e.x) + i32::from(*dx),
            i32::from(e.y) + i32::from(*dy),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// target/runtime(M3 ????,?????????)?
    fn runtime_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("runtime")
    }

    fn load_cache() -> ChunkCache {
        let dir = runtime_dir();
        assert!(
            dir.exists(),
            "target/runtime ???,???? M3 ??(map-cli export)"
        );
        ChunkCache::load(dir.to_str().expect("utf8 path")).expect("load runtime")
    }

    /// ?13 ??:?? runtime/ ??,chunk ????,entities.json ?????
    #[test]
    fn chunk_cache_load() {
        let cache = load_cache();
        let m = cache.manifest();
        assert_eq!(m.width, 2048);
        assert_eq!(m.height, 1536);
        assert_eq!(m.chunks_x, 32);
        assert_eq!(m.chunks_y, 24);
        assert_eq!(
            cache.chunk_count(),
            usize::from(m.chunks_x) * usize::from(m.chunks_y),
            "chunk ????? manifest ???"
        );
        assert_eq!(cache.chunk_count(), 768);

        // entities.json ????:????????????????
        let raw = std::fs::read(runtime_dir().join("entities.json")).expect("read");
        let file: EntitiesFile = serde_json::from_slice(&raw).expect("parse");
        assert!(!file.entities.is_empty(), "entities.json ????");
        assert_eq!(cache.entities(), &file.entities[..]);
    }

    /// ?????????(?10.4):MAPC ?? + ??????? chunk ???
    #[test]
    fn chunk_bytes_forward_and_decode() {
        let cache = load_cache();
        let bytes = cache.get_chunk_bytes(0, 0).expect("chunk (0,0) bytes");
        assert_eq!(&bytes[0..4], b"MAPC");
        let decoded = codec::decode(bytes).expect("decode");
        assert_eq!(&*decoded, cache.get_chunk(0, 0).expect("chunk"));
        assert!(cache.get_chunk_bytes(999, 999).is_none());
        assert!(cache.get_chunk(999, 999).is_none());
    }

    /// ??? anchor/footprint ?? chunk(?10.4 ????)?
    #[test]
    fn entities_in_chunk_filter() {
        let cache = load_cache();
        let m = cache.manifest();
        // ?????????? chunk?
        let total: usize = (0..m.chunks_y)
            .map(|cy| {
                (0..m.chunks_x)
                    .map(|cx| cache.get_entities_in_chunk(cx, cy).len())
                    .sum::<usize>()
            })
            .sum();
        assert!(total >= cache.entities().len(), "??????????? chunk ??????");
        // anchor ?? chunk ????????
        for e in cache.entities() {
            let cx = e.x / CHUNK_SIZE;
            let cy = e.y / CHUNK_SIZE;
            let ids: Vec<u32> = cache
                .get_entities_in_chunk(cx, cy)
                .iter()
                .map(|e| e.id)
                .collect();
            assert!(ids.contains(&e.id), "entity {} ?? anchor ?? chunk", e.id);
        }
    }

    /// tile ???? chunk ????;?? flags ????????
    #[test]
    fn tile_flags_and_terrain_lookup() {
        let cache = load_cache();
        let m = cache.manifest();
        let chunk00 = cache.get_chunk(0, 0).expect("chunk (0,0)");
        assert_eq!(
            cache.get_flags(5, 3),
            chunk00.flags[Chunk::tile_index(5, 3)]
        );
        assert_eq!(
            cache.get_terrain(5, 3),
            chunk00.terrain[Chunk::tile_index(5, 3)]
        );
        // ????? tile?
        let last_cx = m.chunks_x - 1;
        let last_cy = m.chunks_y - 1;
        let chunk_last = cache.get_chunk(last_cx, last_cy).expect("last chunk");
        let x = m.width - 1;
        let y = m.height - 1;
        assert_eq!(
            cache.get_flags(x, y),
            chunk_last.flags[Chunk::tile_index(63, 63)]
        );
        // ??:flags bit0=0 ????(bit0=1 ?????),terrain ?? 0?
        assert_eq!(cache.get_flags(m.width, 0), 0x00);
        assert_eq!(cache.get_terrain(m.width, 0), 0);
    }
}
