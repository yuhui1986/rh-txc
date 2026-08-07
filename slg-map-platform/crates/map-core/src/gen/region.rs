//! 区划划分(M3 §4.5):随机选取 region_count 个陆地种子点,
//! 多源 BFS 生长,每个 tile 归属最近种子;山/河/海为天然边界
//! (不跨越、不归属)。结果写入 chunk.region(id 1..=region_count)。

use std::collections::VecDeque;

use super::{covered_dims, terrain_snapshot, GenerateError, SplitMix64};
use crate::chunk::{Chunk, CHUNK_SIZE};
use crate::gen::config::GenConfig;
use crate::gen::terrain::{TERRAIN_LAKE, TERRAIN_MOUNTAIN, TERRAIN_RIVER, TERRAIN_SEA};

/// 区划划分。种子点确定性 PRNG 拒绝采样;BFS 堆分配(禁令 7)。
pub fn generate_regions(
    chunks: &mut [Box<Chunk>],
    config: &GenConfig,
    heightmap: &[f64],
) -> Result<(), GenerateError> {
    let (w, h) = covered_dims(config);
    let total = w * h;
    let count = usize::from(config.region_count);
    if total == 0 || count == 0 {
        return Ok(());
    }
    let terrain = terrain_snapshot(chunks, config);
    let stride = usize::from(config.width);
    let mut rng = SplitMix64::new(config.seed ^ 0x5245_474E);

    // 种子点:非海、非山、非河的陆地且 heightmap 高于海平面。
    // 连通分量分解(4 邻域,陆地 = 非海/非湖/非山/非河):种子只取最大分量,
    // 保证所有区划生长在主大陆上,校验器连通性检查(§5.2)必然通过。
    let is_land = |t: u8| {
        t != TERRAIN_SEA && t != TERRAIN_LAKE && t != TERRAIN_MOUNTAIN && t != TERRAIN_RIVER
    };
    let mut comp = vec![0u32; total];
    let mut sizes: Vec<usize> = Vec::new();
    let mut comp_queue: VecDeque<usize> = VecDeque::new();
    for i in 0..total {
        if comp[i] != 0 || !is_land(terrain[i]) {
            continue;
        }
        let label = (sizes.len() + 1) as u32;
        let mut size = 0usize;
        comp[i] = label;
        comp_queue.push_back(i);
        while let Some(cur) = comp_queue.pop_front() {
            size += 1;
            let x = cur % w;
            let y = cur / w;
            let neighbors = [
                if x > 0 { Some(cur - 1) } else { None },
                if x + 1 < w { Some(cur + 1) } else { None },
                if y > 0 { Some(cur - w) } else { None },
                if y + 1 < h { Some(cur + w) } else { None },
            ];
            for ni in neighbors.into_iter().flatten() {
                if comp[ni] == 0 && is_land(terrain[ni]) {
                    comp[ni] = label;
                    comp_queue.push_back(ni);
                }
            }
        }
        sizes.push(size);
    }
    let main_label = sizes
        .iter()
        .enumerate()
        .max_by_key(|&(_, s)| s)
        .map(|(i, _)| (i + 1) as u32)
        .unwrap_or(0);

    // 种子点:最大连通分量内、heightmap 高于海平面的陆地。
    let mut seeds: Vec<usize> = Vec::with_capacity(count);
    let mut attempts = 0usize;
    while seeds.len() < count && attempts < count.saturating_mul(1000) {
        attempts += 1;
        let idx = rng.next_usize(total);
        let (x, y) = (idx % w, idx / w);
        let above_sea = heightmap.get(y * stride + x).copied().unwrap_or(0.0) >= config.sea_level;
        if main_label != 0 && comp[idx] == main_label && above_sea && !seeds.contains(&idx) {
            seeds.push(idx);
        }
    }
    if seeds.len() < count {
        return Err(GenerateError::RegionPlacementFailed {
            expected: config.region_count,
        });
    }

    // 多源 BFS:FIFO 保证最近种子优先,平局顺序确定(种子按 id 入队)。
    let mut region = vec![0u16; total];
    let mut queue: VecDeque<u32> = VecDeque::with_capacity(total.min(1 << 16));
    for (i, &s) in seeds.iter().enumerate() {
        region[s] = (i + 1) as u16;
        queue.push_back(s as u32);
    }
    while let Some(cur_u) = queue.pop_front() {
        let cur = cur_u as usize;
        let rid = region[cur];
        let x = cur % w;
        let y = cur / w;
        let neighbors = [
            if x > 0 { Some(cur - 1) } else { None },
            if x + 1 < w { Some(cur + 1) } else { None },
            if y > 0 { Some(cur - w) } else { None },
            if y + 1 < h { Some(cur + w) } else { None },
        ];
        for ni in neighbors.into_iter().flatten() {
            if region[ni] != 0 {
                continue;
            }
            let t = terrain[ni];
            if t == TERRAIN_SEA || t == TERRAIN_LAKE || t == TERRAIN_MOUNTAIN || t == TERRAIN_RIVER
            {
                continue;
            }
            region[ni] = rid;
            queue.push_back(ni as u32);
        }
    }

    // 写回 chunk.region。
    let cs = usize::from(CHUNK_SIZE);
    for chunk in chunks.iter_mut() {
        let bx = usize::from(chunk.coord.cx) * cs;
        let by = usize::from(chunk.coord.cy) * cs;
        for ly in 0..CHUNK_SIZE {
            for lx in 0..CHUNK_SIZE {
                let gx = bx + usize::from(lx);
                let gy = by + usize::from(ly);
                if gx < w && gy < h {
                    chunk.region[Chunk::tile_index(lx, ly)] = region[gy * w + gx];
                }
            }
        }
    }
    Ok(())
}
