//! 地形底图生成(M3 §4.2)。
//!
//! Simplex fBm 生成 heightmap(归一化到 [0,1]),湿度由第二个 noise 层
//! (种子 +1)决定;按阈值映射为 terrain 枚举(架构 §4.7 草案 v0):
//! 0 平原 / 1 森林 / 2 山 / 3 河 / 4 湖 / 5 海 / 6 路 / 7 沙地
//! (沙地 = 海的 8 邻域陆地)。同时把量化高程(0–255)写入
//! chunk.elevation。heightmap 以独立函数暴露,供河流/区划生成复用。

use noise::{Fbm, MultiFractal, NoiseFn, Simplex};

use super::config::GenConfig;
use crate::chunk::{Chunk, ChunkCoord, CHUNK_SIZE};

/// terrain 枚举值(与 apps/editor/src/utils/terrainColors.ts 一致)。
pub const TERRAIN_PLAIN: u8 = 0;
pub const TERRAIN_FOREST: u8 = 1;
pub const TERRAIN_MOUNTAIN: u8 = 2;
pub const TERRAIN_RIVER: u8 = 3;
pub const TERRAIN_LAKE: u8 = 4;
pub const TERRAIN_SEA: u8 = 5;
pub const TERRAIN_ROAD: u8 = 6;
pub const TERRAIN_SAND: u8 = 7;

/// 静态通行性判据(架构 §4.2/§4.7,M4 §4.2):海/湖/山阻挡,其余可通行。
/// 该函数是 chunk.flags bit0 的唯一事实来源,校验器与生成管线共用,
/// 避免规则分叉。
pub fn is_walkable_terrain(terrain: u8) -> bool {
    !matches!(terrain, TERRAIN_SEA | TERRAIN_LAKE | TERRAIN_MOUNTAIN)
}

/// 高程 heightmap(归一化 [0,1],行主序,步长 = config.width)。
///
/// 与 generate_terrain 内部使用同一 noise 参数,确定性一致;
/// 河流(§4.3)/区划(§4.5)以此作输入。
pub fn heightmap(config: &GenConfig) -> Vec<f64> {
    let width = usize::from(config.width);
    let height = usize::from(config.height);
    let elevation_noise = Fbm::<Simplex>::new(config.seed as u32)
        .set_octaves(6)
        .set_frequency(0.002)
        .set_lacunarity(2.0)
        .set_persistence(0.5);
    let mut h = vec![0.0f64; width * height];
    for y in 0..height {
        for x in 0..width {
            h[y * width + x] = normalize(elevation_noise.get([x as f64, y as f64]));
        }
    }
    h
}

/// 生成地形底图,chunks 按行主序(cy 外层、cx 内层)。
///
/// width/height 非 CHUNK_SIZE 整数倍时,超出最后一个完整 chunk 的 tile
/// 无法用 chunk 格式表示,直接截断(合法性由 T3 校验器负责)。
pub fn generate_terrain(config: &GenConfig) -> Vec<Box<Chunk>> {
    let h = heightmap(config);
    terrain_from_heightmap(config, &h)
}

/// 由现成 heightmap 生成地形底图(generate_terrain 的可复用内核)。
pub fn terrain_from_heightmap(config: &GenConfig, heightmap: &[f64]) -> Vec<Box<Chunk>> {
    let width = usize::from(config.width);
    let height = usize::from(config.height);
    // 湿度层:不同种子,频率略高。
    let moisture_noise = Fbm::<Simplex>::new((config.seed as u32).wrapping_add(1))
        .set_octaves(4)
        .set_frequency(0.003)
        .set_lacunarity(2.0)
        .set_persistence(0.5);

    let forest_threshold = 1.0 - config.forest_density.clamp(0.0, 1.0);
    let total = width * height;
    let mut terrain = vec![TERRAIN_PLAIN; total];
    let mut elevation = vec![0u8; total];
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let h = heightmap[idx];
            let m = normalize(moisture_noise.get([x as f64, y as f64]));
            elevation[idx] = (h * 255.0) as u8;
            terrain[idx] = if h < config.sea_level {
                TERRAIN_SEA
            } else if h >= config.mountain_level {
                TERRAIN_MOUNTAIN
            } else if m >= forest_threshold {
                TERRAIN_FOREST
            } else {
                TERRAIN_PLAIN
            };
        }
    }

    // 沙地:海的 8 邻域陆地(基于原始 terrain 快照,单次遍历)。
    let base = terrain.clone();
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            if base[idx] != TERRAIN_SEA && has_sea_neighbor(&base, width, height, x, y) {
                terrain[idx] = TERRAIN_SAND;
            }
        }
    }

    carve_chunks(&terrain, &elevation, width, config.width, config.height)
}

/// heightmap ∈ [-1, 1] → [0, 1](越界钳制,保证确定性)。
fn normalize(v: f64) -> f64 {
    ((v + 1.0) / 2.0).clamp(0.0, 1.0)
}

fn has_sea_neighbor(grid: &[u8], width: usize, height: usize, x: usize, y: usize) -> bool {
    let x1 = (x + 2).min(width);
    let y1 = (y + 2).min(height);
    for ny in y.saturating_sub(1)..y1 {
        for nx in x.saturating_sub(1)..x1 {
            if (nx != x || ny != y) && grid[ny * width + nx] == TERRAIN_SEA {
                return true;
            }
        }
    }
    false
}

/// 把全局 tile 网格切分为 chunk(行主序)。
fn carve_chunks(
    terrain: &[u8],
    elevation: &[u8],
    width: usize,
    width_tiles: u16,
    height_tiles: u16,
) -> Vec<Box<Chunk>> {
    let chunks_x = u32::from(width_tiles) / u32::from(CHUNK_SIZE);
    let chunks_y = u32::from(height_tiles) / u32::from(CHUNK_SIZE);
    let cs = usize::from(CHUNK_SIZE);
    let mut chunks = Vec::with_capacity((chunks_x * chunks_y) as usize);
    for cy in 0..chunks_y as u16 {
        for cx in 0..chunks_x as u16 {
            let mut chunk = Chunk::new(ChunkCoord { cx, cy });
            for ly in 0..CHUNK_SIZE {
                for lx in 0..CHUNK_SIZE {
                    let src = (usize::from(cy) * cs + usize::from(ly)) * width
                        + usize::from(cx) * cs
                        + usize::from(lx);
                    let dst = Chunk::tile_index(lx, ly);
                    chunk.terrain[dst] = terrain[src];
                    chunk.elevation[dst] = elevation[src];
                }
            }
            chunks.push(chunk);
        }
    }
    chunks
}
