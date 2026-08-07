//! 测试支持工具:构造最小 runtime 目录(§13 测试规格)。
//!
//! 仅供本 crate 单元测试与 tests/integration.rs 使用,
//! 生产代码路径不依赖本模块。

use std::path::Path;

use map_core::export::manifest::{Manifest, ManifestChunk};
use map_core::gen::terrain::{is_walkable_terrain, TERRAIN_PLAIN};
use map_core::{codec, Chunk, ChunkCoord, EntitiesFile, Entity, CHUNK_SIZE};

use crate::state::chunk_cache::ChunkCache;

/// tile 覆盖项:(x, y, terrain, flags)。
pub type TileOverride = (u16, u16, u8, u8);

/// 便捷构造:按 terrain 自动推导 flags bit0(is_walkable_terrain)。
pub fn terrain_tile(x: u16, y: u16, terrain: u8) -> TileOverride {
    (x, y, terrain, u8::from(is_walkable_terrain(terrain)))
}

/// 在 `dir` 构造 `chunks_x * chunks_y` 个 chunk 的 runtime 目录并加载。
///
/// 默认全部平原(terrain=0)且可通行(flags bit0=1);
/// `overrides` 中的 tile 按 (terrain, flags) 覆盖;entities.json 为空。
pub fn build_runtime(
    dir: &Path,
    chunks_x: u16,
    chunks_y: u16,
    overrides: &[TileOverride],
) -> ChunkCache {
    build_runtime_with_entities(dir, chunks_x, chunks_y, overrides, Vec::new())
}

/// 同 build_runtime,允许指定 entities.json 内容(§10.4 EntityData 测试用)。
pub fn build_runtime_with_entities(
    dir: &Path,
    chunks_x: u16,
    chunks_y: u16,
    overrides: &[TileOverride],
    entities: Vec<Entity>,
) -> ChunkCache {
    std::fs::create_dir_all(dir.join("chunks")).expect("mkdir chunks/");
    let default_flags = u8::from(is_walkable_terrain(TERRAIN_PLAIN));
    let mut chunk_entries = Vec::with_capacity(usize::from(chunks_x) * usize::from(chunks_y));
    for cy in 0..chunks_y {
        for cx in 0..chunks_x {
            let mut chunk = Chunk::new(ChunkCoord { cx, cy });
            chunk.flags.fill(default_flags);
            for &(x, y, terrain, flags) in overrides {
                if x / CHUNK_SIZE == cx && y / CHUNK_SIZE == cy {
                    let idx = Chunk::tile_index(x % CHUNK_SIZE, y % CHUNK_SIZE);
                    chunk.terrain[idx] = terrain;
                    chunk.flags[idx] = flags;
                }
            }
            let file = format!("c_{cx:04}_{cy:04}.bin");
            std::fs::write(
                dir.join("chunks").join(&file),
                codec::encode(&chunk).expect("encode chunk"),
            )
            .expect("write chunk");
            chunk_entries.push(ManifestChunk { cx, cy, file });
        }
    }
    let manifest = Manifest {
        format_version: 1,
        width: chunks_x * CHUNK_SIZE,
        height: chunks_y * CHUNK_SIZE,
        chunk_size: CHUNK_SIZE,
        chunks_x,
        chunks_y,
        chunks: chunk_entries,
        generated_at: "test".into(),
        generator_seed: 0,
    };
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec(&manifest).expect("serialize manifest"),
    )
    .expect("write manifest");
    std::fs::write(
        dir.join("entities.json"),
        serde_json::to_vec(&EntitiesFile { entities }).expect("serialize entities"),
    )
    .expect("write entities");
    ChunkCache::load(dir.to_str().expect("utf8 path")).expect("load test runtime")
}
