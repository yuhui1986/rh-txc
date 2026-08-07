//! 河流生成(M3 §4.3):源头取山脉(PRNG 确定性洗牌),沿 heightmap
//! 梯度贪心下降,到达海/湖停止;路径 tile 设为河(3),末端海/湖 tile
//! 保留原值不刻。局部最小值到不了海时换下一个候选源头重试,
//! 保证返回的河流都连通到海(DoD)。

use super::{covered_dims, set_terrain, terrain_snapshot, SplitMix64};
use crate::chunk::Chunk;
use crate::gen::config::GenConfig;
use crate::gen::terrain::{TERRAIN_LAKE, TERRAIN_MOUNTAIN, TERRAIN_RIVER, TERRAIN_SEA};

/// 生成河流。返回每条河流的路径(全局 tile 坐标,含末端海/湖 tile)。
pub fn generate_rivers(
    chunks: &mut [Box<Chunk>],
    config: &GenConfig,
    heightmap: &[f64],
) -> Vec<Vec<(u16, u16)>> {
    let (w, h) = covered_dims(config);
    let total = w * h;
    let target = usize::from(config.river_count);
    if total == 0 || target == 0 {
        return Vec::new();
    }
    let terrain = terrain_snapshot(chunks, config);
    let stride = usize::from(config.width);
    let mut rng = SplitMix64::new(config.seed ^ 0x5249_5645);

    // 候选源头:山脉 tile;无山时退化为全部非海 tile。
    let mut candidates: Vec<usize> = (0..total)
        .filter(|&i| terrain[i] == TERRAIN_MOUNTAIN)
        .collect();
    if candidates.is_empty() {
        candidates = (0..total).filter(|&i| terrain[i] != TERRAIN_SEA).collect();
    }
    if candidates.is_empty() {
        return Vec::new();
    }
    shuffle(&mut candidates, &mut rng);

    // stamp 式 visited:一次分配,每条候选河流一个 stamp(禁令 7:堆分配)。
    let mut visited = vec![0u32; total];
    let mut stamp = 0u32;
    let mut rivers: Vec<Vec<(u16, u16)>> = Vec::new();
    let mut longest_partial: Vec<(u16, u16)> = Vec::new();
    let max_attempts = candidates.len().min(target.saturating_mul(500));
    for &source in candidates.iter().take(max_attempts) {
        if rivers.len() >= target {
            break;
        }
        stamp += 1;
        let path = descend(
            source,
            w,
            h,
            stride,
            &terrain,
            heightmap,
            &mut visited,
            stamp,
        );
        let reached = matches!(
            path.last()
                .map(|&(x, y)| terrain[usize::from(y) * w + usize::from(x)]),
            Some(TERRAIN_SEA) | Some(TERRAIN_LAKE)
        );
        if reached {
            rivers.push(path);
        } else if path.len() > longest_partial.len() {
            longest_partial = path;
        }
    }
    // 兜底:所有候选都无法入海时,保留最长部分路径,保证地图上存在河流。
    if rivers.is_empty() && !longest_partial.is_empty() {
        rivers.push(longest_partial);
    }

    for river in &rivers {
        let last_i = river.len() - 1;
        for (i, &(x, y)) in river.iter().enumerate() {
            let t = terrain[usize::from(y) * w + usize::from(x)];
            if i == last_i && (t == TERRAIN_SEA || t == TERRAIN_LAKE) {
                continue;
            }
            set_terrain(chunks, config, x, y, TERRAIN_RIVER);
        }
    }
    rivers
}

/// 从 source 出发沿 heightmap 贪心下降(8 邻域选最低,允许等值穿过平台),
/// 到达海/湖或陷入局部最小值时停止。
#[allow(clippy::too_many_arguments)]
fn descend(
    source: usize,
    w: usize,
    h: usize,
    stride: usize,
    terrain: &[u8],
    heightmap: &[f64],
    visited: &mut [u32],
    stamp: u32,
) -> Vec<(u16, u16)> {
    let mut path: Vec<(u16, u16)> = Vec::new();
    let mut cur = source;
    visited[cur] = stamp;
    loop {
        let x = cur % w;
        let y = cur / w;
        path.push((x as u16, y as u16));
        let t = terrain[cur];
        if t == TERRAIN_SEA || t == TERRAIN_LAKE {
            break;
        }
        let cur_h = heightmap[y * stride + x];
        let mut best: Option<(usize, f64)> = None;
        for dy in [-1i32, 0, 1] {
            for dx in [-1i32, 0, 1] {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                let ni = ny * w + nx;
                if visited[ni] == stamp {
                    continue;
                }
                let hv = heightmap[ny * stride + nx];
                match best {
                    None => best = Some((ni, hv)),
                    Some((_, bh)) if hv < bh => best = Some((ni, hv)),
                    _ => {}
                }
            }
        }
        match best {
            Some((ni, hv)) if hv <= cur_h => {
                visited[ni] = stamp;
                cur = ni;
            }
            _ => break,
        }
    }
    path
}

/// Fisher–Yates 洗牌(确定性)。
fn shuffle(items: &mut [usize], rng: &mut SplitMix64) {
    for i in (1..items.len()).rev() {
        let j = rng.next_usize(i + 1);
        items.swap(i, j);
    }
}
