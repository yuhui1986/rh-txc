//! 程序化生成模块(M3 §4)。
//!
//! T0:生成配置 + 地形底图;T1:河流/道路/区划。
//! 实体散布与顶层 generate_map() 由后续任务实现。

pub mod config;
pub mod entity;
pub mod region;
pub mod river;
pub mod road;
pub mod terrain;

pub use config::GenConfig;
pub use entity::{city_positions, generate_entities};
pub use region::generate_regions;
pub use river::generate_rivers;
pub use road::generate_roads;
pub use terrain::{generate_terrain, heightmap, is_walkable_terrain, terrain_from_heightmap};

use std::collections::BTreeSet;

use crate::chunk::{Chunk, CHUNK_SIZE};
use crate::entity::{Entity, Region};

/// 简易确定性 PRNG(SplitMix64):M3 不引入 rand 依赖,
/// 生成中的所有"随机"选择由 seed 唯一决定(禁令 1)。
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 取 [0, bound) 内的值;bound == 0 时返回 0。
    pub(crate) fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }
}

/// 覆盖尺寸(tile 数):截断到 CHUNK_SIZE 整数倍,与 generate_terrain
/// 的 chunk 网格一致。
pub(crate) fn covered_dims(config: &GenConfig) -> (usize, usize) {
    let cs = usize::from(CHUNK_SIZE);
    (
        usize::from(config.width) / cs * cs,
        usize::from(config.height) / cs * cs,
    )
}

/// 全局 terrain 网格快照(行主序,步长 = 覆盖宽度)。
pub(crate) fn terrain_snapshot(chunks: &[Box<Chunk>], config: &GenConfig) -> Vec<u8> {
    let (w, h) = covered_dims(config);
    let cs = usize::from(CHUNK_SIZE);
    let mut grid = vec![0u8; w * h];
    for chunk in chunks {
        let bx = usize::from(chunk.coord.cx) * cs;
        let by = usize::from(chunk.coord.cy) * cs;
        for ly in 0..CHUNK_SIZE {
            for lx in 0..CHUNK_SIZE {
                let gx = bx + usize::from(lx);
                let gy = by + usize::from(ly);
                if gx < w && gy < h {
                    grid[gy * w + gx] = chunk.terrain[Chunk::tile_index(lx, ly)];
                }
            }
        }
    }
    grid
}

/// 写单个 terrain tile(chunks 须为 generate_terrain 产出的行主序完整网格)。
pub(crate) fn set_terrain(
    chunks: &mut [Box<Chunk>],
    config: &GenConfig,
    x: u16,
    y: u16,
    value: u8,
) {
    let chunks_x = config.width / CHUNK_SIZE;
    let (cx, cy) = (x / CHUNK_SIZE, y / CHUNK_SIZE);
    let idx = usize::from(cy) * usize::from(chunks_x) + usize::from(cx);
    chunks[idx].terrain[Chunk::tile_index(x % CHUNK_SIZE, y % CHUNK_SIZE)] = value;
}
/// 区划 id 网格快照(行主序,步长 = 覆盖宽度;与 terrain_snapshot 同构)。
pub(crate) fn region_snapshot(chunks: &[Box<Chunk>], config: &GenConfig) -> Vec<u16> {
    let (w, h) = covered_dims(config);
    let cs = usize::from(CHUNK_SIZE);
    let mut grid = vec![0u16; w * h];
    for chunk in chunks {
        let bx = usize::from(chunk.coord.cx) * cs;
        let by = usize::from(chunk.coord.cy) * cs;
        for ly in 0..CHUNK_SIZE {
            for lx in 0..CHUNK_SIZE {
                let gx = bx + usize::from(lx);
                let gy = by + usize::from(ly);
                if gx < w && gy < h {
                    grid[gy * w + gx] = chunk.region[Chunk::tile_index(lx, ly)];
                }
            }
        }
    }
    grid
}

/// 程序化生成错误类型(M3 §4.8)。
#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("invalid map dimensions: {width}x{height} (must be multiples of 64)")]
    InvalidDimensions { width: u16, height: u16 },

    #[error("region generation failed: could not place all {expected} regions")]
    RegionPlacementFailed { expected: u8 },

    #[error("entity placement failed: overlap detected for entity {entity_id}")]
    EntityOverlap { entity_id: u32 },

    #[error("river generation failed: could not reach sea from source {source_idx}")]
    RiverNoOutlet { source_idx: usize },
}

/// 完整地图生成结果(M3 §4.9)。
pub struct GeneratedMap {
    pub chunks: Vec<Box<Chunk>>,
    pub entities: Vec<Entity>,
    pub regions: Vec<Region>,
    pub config: GenConfig,
    /// 高度图,用于调试/可视化。
    pub heightmap: Vec<f64>,
}

/// 一键生成完整地图(§4.9):
/// 地形 → 河流 → 区划 → 道路(连接 NPC 城)→ 实体散布 → 组装 Region 列表。
pub fn generate_map(config: &GenConfig) -> Result<GeneratedMap, GenerateError> {
    if config.width == 0
        || config.height == 0
        || !config.width.is_multiple_of(CHUNK_SIZE)
        || !config.height.is_multiple_of(CHUNK_SIZE)
    {
        return Err(GenerateError::InvalidDimensions {
            width: config.width,
            height: config.height,
        });
    }
    let heightmap = heightmap(config);
    let mut chunks = terrain_from_heightmap(config, &heightmap);
    let rivers = generate_rivers(&mut chunks, config, &heightmap);
    generate_regions(&mut chunks, config, &heightmap)?;
    let cities = city_positions(&chunks, config);
    generate_roads(&mut chunks, &cities, config);
    apply_walk_flags(&mut chunks);
    let entities = generate_entities(&chunks, config, &rivers);
    let regions = build_regions(&chunks, config, &entities);
    Ok(GeneratedMap {
        chunks,
        entities,
        regions,
        config: config.clone(),
        heightmap,
    })
}

/// 按 terrain 写入 chunk.flags bit0 静态通行位(M4 §4.2 契约:bit0=1 可通行)。
/// 河流/道路生成会改写 terrain,故必须在全部 terrain 定型后调用。
/// 其余位(含架构 §4.2 的 bit1 实体占用)一期不写,保持 0。
fn apply_walk_flags(chunks: &mut [Box<Chunk>]) {
    for chunk in chunks.iter_mut() {
        for i in 0..chunk.terrain.len() {
            let walkable = u8::from(is_walkable_terrain(chunk.terrain[i]));
            chunk.flags[i] = (chunk.flags[i] & !1) | walkable;
        }
    }
}

/// 从 chunk.region 网格 + 实体组装 Region 规范列表(§4.6):
/// center 取区划 tile 质心,neighbors 取网格 4 邻域邻接关系,
/// strategic_points 取该区划内的实体锚点。level 一期固定为 1。
fn build_regions(chunks: &[Box<Chunk>], config: &GenConfig, entities: &[Entity]) -> Vec<Region> {
    let (w, h) = covered_dims(config);
    let count = usize::from(config.region_count);
    let region = region_snapshot(chunks, config);
    let mut sum_x = vec![0u64; count];
    let mut sum_y = vec![0u64; count];
    let mut cnt = vec![0u64; count];
    for (i, &r) in region.iter().enumerate() {
        if r == 0 {
            continue;
        }
        let ri = usize::from(r) - 1;
        if ri >= count {
            continue;
        }
        sum_x[ri] += (i % w) as u64;
        sum_y[ri] += (i / w) as u64;
        cnt[ri] += 1;
    }
    let mut adj: BTreeSet<(u16, u16)> = BTreeSet::new();
    for y in 0..h {
        for x in 0..w {
            let r = region[y * w + x];
            if r == 0 {
                continue;
            }
            if x + 1 < w {
                let r2 = region[y * w + x + 1];
                if r2 != 0 && r2 != r {
                    adj.insert((r.min(r2), r.max(r2)));
                }
            }
            if y + 1 < h {
                let r2 = region[(y + 1) * w + x];
                if r2 != 0 && r2 != r {
                    adj.insert((r.min(r2), r.max(r2)));
                }
            }
        }
    }
    let mut regions: Vec<Region> = Vec::new();
    for ri in 0..count {
        let Some(cx) = sum_x[ri].checked_div(cnt[ri]) else {
            continue;
        };
        let Some(cy) = sum_y[ri].checked_div(cnt[ri]) else {
            continue;
        };
        let id = (ri + 1) as u16;
        let center = (cx as u16, cy as u16);
        let neighbors: Vec<u16> = adj
            .iter()
            .filter_map(|&(a, b)| {
                if a == id {
                    Some(b)
                } else if b == id {
                    Some(a)
                } else {
                    None
                }
            })
            .collect();
        let strategic_points: Vec<(u16, u16)> = entities
            .iter()
            .filter(|e| region.get(usize::from(e.y) * w + usize::from(e.x)) == Some(&id))
            .map(|e| (e.x, e.y))
            .collect();
        regions.push(Region {
            id,
            name: format!("Region {id}"),
            level: 1,
            center,
            neighbors,
            strategic_points,
        });
    }
    regions
}
