//! chunk 静态数据缓存(M5 详细设计 §5)。
//!
//! 启动时从 runtime/ 目录加载以下产物(M3 导出管线生成):
//! - `manifest.json` — 地图元数据(尺寸、chunk 索引)
//! - `chunks/*.bin` — chunk 二进制(16B header + zstd 压缩 payload)
//! - `entities.json` — 实体列表(JSON,与 map-core Entity 同 schema)
//!
//! `entities` 字段的 Entity 即 map-core 规范类型
//! (crates/map-core/src/entity.rs, M3 落地):
//!   Entity { id: u32, kind: EntityKind, x: u16, y: u16,
//!            footprint: Vec<(i8,i8)>, owner: u16, props: BTreeMap<String,String> }
//! 其中 `owner` 仅为初始归属/种子配置(0=无);
//! **运行时归属由动态层(OccupationMap 等)持有,Entity.owner 只是初始值**
//! (架构 §4.5/§7)。
//!
//! ChunkCache 只读(禁令 2):加载后运行时不得修改。

use std::collections::HashMap;
use std::path::Path;

use map_core::export::manifest::Manifest;
use map_core::{codec, Chunk, EntitiesFile, Entity, CHUNK_SIZE};

use crate::error::ServerError;

/// chunk 静态数据缓存(只读,启动时加载)。
pub struct ChunkCache {
    /// 解码后的 chunk 数据,用于 flags/terrain 查询。
    chunks: HashMap<(u16, u16), Box<Chunk>>,
    /// chunk 原始文件字节(16B header + zstd payload)。
    /// §10.4:ChunkData 协议消息直接转发该字节,不重新编码。
    chunk_bytes: HashMap<(u16, u16), Vec<u8>>,
    /// 从 entities.json 反序列化的实体列表(map-core Entity)。
    entities: Vec<Entity>,
    /// 从 manifest.json 反序列化的地图元数据。
    manifest: Manifest,
}

impl ChunkCache {
    /// 从 runtime/ 目录加载全部 chunk 与实体。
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

        Ok(Self {
            chunks,
            chunk_bytes,
            entities: entities_file.entities,
            manifest,
        })
    }

    /// 获取 chunk。
    pub fn get_chunk(&self, cx: u16, cy: u16) -> Option<&Chunk> {
        self.chunks.get(&(cx, cy)).map(|c| c.as_ref())
    }

    /// 获取 chunk 的原始二进制(用于 ChunkData 协议消息,直接转发)。
    pub fn get_chunk_bytes(&self, cx: u16, cy: u16) -> Option<&[u8]> {
        self.chunk_bytes.get(&(cx, cy)).map(Vec::as_slice)
    }

    /// 获取指定 chunk 覆盖范围内的实体(按 anchor/footprint 过滤,§10.4)。
    ///
    /// 实体的 anchor(x,y) 或任一 footprint 格子(anchor + offset)落在
    /// chunk 矩形范围内即视为属于该 chunk。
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

    /// 获取 tile 的 flags(用于寻路/阻挡判定;bit0=1 可通行,
    /// map-core/M4 锁定契约,见 gen::apply_walk_flags 与 wasm path §4.2)。
    ///
    /// 越界或不存在的 chunk 返回 `0x00`(bit0=0,不可通行),
    /// 保证占地/寻路不会把地图外当作可通行区域。
    pub fn get_flags(&self, x: u16, y: u16) -> u8 {
        self.tile_field(x, y, |c, i| c.flags[i]).unwrap_or(0x00)
    }

    /// 获取 tile 的 terrain;越界返回 0。
    pub fn get_terrain(&self, x: u16, y: u16) -> u8 {
        self.tile_field(x, y, |c, i| c.terrain[i]).unwrap_or(0)
    }

    /// 地图元数据(manifest.json)。
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// 实体列表(entities.json)。
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// 已加载 chunk 数量。
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// 读取 tile 级字段:定位 chunk 与 chunk 内下标后取值。
    fn tile_field<T>(&self, x: u16, y: u16, f: impl Fn(&Chunk, usize) -> T) -> Option<T> {
        let cx = x / CHUNK_SIZE;
        let cy = y / CHUNK_SIZE;
        let chunk = self.chunks.get(&(cx, cy))?;
        let idx = Chunk::tile_index(x % CHUNK_SIZE, y % CHUNK_SIZE);
        Some(f(chunk, idx))
    }
}

/// 读 JSON 文件并反序列化;IO/解析失败都归为地图加载错误(带文件上下文)。
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ServerError> {
    let bytes = std::fs::read(path)
        .map_err(|e| ServerError::MapLoadError(format!("read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ServerError::MapLoadError(format!("parse {}: {e}", path.display())))
}

/// 判断实体是否与矩形相交:anchor 或任一 footprint 格子落在矩形内。
/// 使用 i32 避免负偏移在地图边缘下溢。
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

    /// target/runtime(M3 导出产物,仓库工作流保证存在)。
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
            "target/runtime 不存在,请先运行 M3 导出(map-cli export)"
        );
        ChunkCache::load(dir.to_str().expect("utf8 path")).expect("load runtime")
    }

    /// §13 用例:加载 runtime/ 成功,chunk 数量正确,entities.json 加载验证。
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
            "chunk 数量应等于 manifest 索引数"
        );
        assert_eq!(cache.chunk_count(), 768);

        // entities.json 加载验证:与直接反序列化文件内容完全一致。
        let raw = std::fs::read(runtime_dir().join("entities.json")).expect("read");
        let file: EntitiesFile = serde_json::from_slice(&raw).expect("parse");
        assert!(!file.entities.is_empty(), "entities.json 不应为空");
        assert_eq!(cache.entities(), &file.entities[..]);
    }

    /// 原始字节可直接转发(§10.4):MAPC 魔数 + 解码结果与缓存 chunk 一致。
    #[test]
    fn chunk_bytes_forward_and_decode() {
        let cache = load_cache();
        let bytes = cache.get_chunk_bytes(0, 0).expect("chunk (0,0) bytes");
        assert_eq!(&bytes[0..4], b"MAPC");
        let decoded = codec::decode(bytes).expect("decode");
        assert_eq!(decoded.as_ref(), cache.get_chunk(0, 0).expect("chunk"));
        assert!(cache.get_chunk_bytes(999, 999).is_none());
        assert!(cache.get_chunk(999, 999).is_none());
    }

    /// 实体按 anchor/footprint 归属 chunk(§10.4 过滤规则)。
    #[test]
    fn entities_in_chunk_filter() {
        let cache = load_cache();
        let m = cache.manifest();
        // 每个实体至少归属一个 chunk。
        let total: usize = (0..m.chunks_y)
            .map(|cy| {
                (0..m.chunks_x)
                    .map(|cx| cache.get_entities_in_chunk(cx, cy).len())
                    .sum::<usize>()
            })
            .sum();
        assert!(
            total >= cache.entities().len(),
            "每个实体至少出现在一个 chunk 的过滤结果中"
        );
        // anchor 所在 chunk 必然包含该实体。
        for e in cache.entities() {
            let cx = e.x / CHUNK_SIZE;
            let cy = e.y / CHUNK_SIZE;
            let ids: Vec<u32> = cache
                .get_entities_in_chunk(cx, cy)
                .iter()
                .map(|e| e.id)
                .collect();
            assert!(
                ids.contains(&e.id),
                "entity {} 应在 anchor 所在 chunk",
                e.id
            );
        }
    }

    /// tile 级查询与 chunk 数据一致;越界 flags 按不可通行处理。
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
        // 地图右下角 tile。
        let last_cx = m.chunks_x - 1;
        let last_cy = m.chunks_y - 1;
        let chunk_last = cache.get_chunk(last_cx, last_cy).expect("last chunk");
        let x = m.width - 1;
        let y = m.height - 1;
        assert_eq!(
            cache.get_flags(x, y),
            chunk_last.flags[Chunk::tile_index(63, 63)]
        );
        // 越界:flags bit0=0 不可通行(bit0=1 可通行契约),terrain 返回 0。
        assert_eq!(cache.get_flags(m.width, 0), 0x00);
        assert_eq!(cache.get_terrain(m.width, 0), 0);
    }
}
