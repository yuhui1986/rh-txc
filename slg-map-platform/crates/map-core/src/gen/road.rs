//! 道路网生成(M3 §4.4):Prim 最近邻顺序 A* 连接 NPC 城市,
//! 路径 tile 设为路(6);河/海/湖 tile 不覆盖(道路在河流处视为渡口)。
//! 直线代价 10、对角 14(定点数),山脉代价 ×3。搜索空间限制在
//! 端点包围盒内并逐级放大(禁令 6:A* 性能)。

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::{covered_dims, set_terrain, terrain_snapshot};
use crate::chunk::Chunk;
use crate::gen::config::GenConfig;
use crate::gen::terrain::{
    TERRAIN_LAKE, TERRAIN_MOUNTAIN, TERRAIN_RIVER, TERRAIN_ROAD, TERRAIN_SEA,
};

/// 8 方向:(dx, dy, 定点代价)。对角 14 ≈ 10×√2。
const DIRS: [(i32, i32, u32); 8] = [
    (1, 0, 10),
    (-1, 0, 10),
    (0, 1, 10),
    (0, -1, 10),
    (1, 1, 14),
    (1, -1, 14),
    (-1, 1, 14),
    (-1, -1, 14),
];

/// 生成道路网:cities 为 NPC 城锚点(全局 tile 坐标)。
pub fn generate_roads(chunks: &mut [Box<Chunk>], cities: &[(u16, u16)], config: &GenConfig) {
    if cities.len() < 2 {
        return;
    }
    let (w, h) = covered_dims(config);
    if w == 0 || h == 0 {
        return;
    }
    let terrain = terrain_snapshot(chunks, config);

    // Prim 最近邻确定连接顺序(确定性)。
    let n = cities.len();
    let mut connected = vec![false; n];
    connected[0] = true;
    let mut pairs: Vec<(usize, usize)> = Vec::with_capacity(n - 1);
    for _ in 1..n {
        let mut best: Option<(usize, usize, u64)> = None;
        for (i, &ci) in cities.iter().enumerate() {
            if !connected[i] {
                continue;
            }
            for (j, &cj) in cities.iter().enumerate() {
                if connected[j] {
                    continue;
                }
                let dx = i64::from(ci.0) - i64::from(cj.0);
                let dy = i64::from(ci.1) - i64::from(cj.1);
                let d = (dx * dx + dy * dy) as u64;
                match best {
                    None => best = Some((i, j, d)),
                    Some((_, _, bd)) if d < bd => best = Some((i, j, d)),
                    _ => {}
                }
            }
        }
        if let Some((i, j, _)) = best {
            connected[j] = true;
            pairs.push((i, j));
        }
    }

    for (i, j) in pairs {
        if let Some(path) = find_path(&terrain, w, h, cities[i], cities[j]) {
            for &(x, y) in &path {
                let t = terrain[usize::from(y) * w + usize::from(x)];
                if t != TERRAIN_RIVER && t != TERRAIN_SEA && t != TERRAIN_LAKE {
                    set_terrain(chunks, config, x, y, TERRAIN_ROAD);
                }
            }
        }
    }
}

/// 包围盒逐级放大(128 → 512 → 全图)的 A* 寻路。
fn find_path(
    terrain: &[u8],
    w: usize,
    h: usize,
    a: (u16, u16),
    b: (u16, u16),
) -> Option<Vec<(u16, u16)>> {
    let (ax, ay) = (usize::from(a.0), usize::from(a.1));
    let (bx, by) = (usize::from(b.0), usize::from(b.1));
    if !passable(terrain, w, ax, ay) || !passable(terrain, w, bx, by) {
        return None;
    }
    for margin in [128usize, 512, usize::MAX] {
        let x0 = ax.min(bx).saturating_sub(margin);
        let y0 = ay.min(by).saturating_sub(margin);
        let x1 = w.min(ax.max(bx).saturating_add(margin.saturating_add(1)));
        let y1 = h.min(ay.max(by).saturating_add(margin.saturating_add(1)));
        if let Some(path) = astar(terrain, w, x0, y0, x1, y1, a, b) {
            return Some(path);
        }
    }
    None
}

fn passable(terrain: &[u8], w: usize, x: usize, y: usize) -> bool {
    matches!(
        terrain.get(y * w + x),
        Some(&t) if t != TERRAIN_SEA && t != TERRAIN_LAKE
    )
}

/// 八方向 A*(定点代价),返回全局坐标路径(含两端点)。
#[allow(clippy::too_many_arguments)]
fn astar(
    terrain: &[u8],
    w: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    start: (u16, u16),
    goal: (u16, u16),
) -> Option<Vec<(u16, u16)>> {
    let bw = x1 - x0;
    let bh = y1 - y0;
    let n = bw * bh;
    let mut g_score = vec![u32::MAX; n];
    let mut came_from = vec![u32::MAX; n];
    let (sx, sy) = (usize::from(start.0), usize::from(start.1));
    let (gx, gy) = (usize::from(goal.0), usize::from(goal.1));
    let start_i = (sx - x0) + (sy - y0) * bw;
    let goal_i = (gx - x0) + (gy - y0) * bw;
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    g_score[start_i] = 0;
    heap.push(Reverse((heuristic(sx, sy, gx, gy), start_i as u32)));

    while let Some(Reverse((f, cur_u))) = heap.pop() {
        let cur = cur_u as usize;
        if cur == goal_i {
            return Some(reconstruct(&came_from, cur, x0, y0, bw));
        }
        let cx = x0 + cur % bw;
        let cy = y0 + cur / bw;
        let cur_g = g_score[cur];
        if f > cur_g + heuristic(cx, cy, gx, gy) {
            continue; // 过期条目
        }
        for &(dx, dy, cost) in &DIRS {
            let nx = cx as i64 + i64::from(dx);
            let ny = cy as i64 + i64::from(dy);
            if nx < x0 as i64 || ny < y0 as i64 || nx >= x1 as i64 || ny >= y1 as i64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            let t = terrain[ny * w + nx];
            if t == TERRAIN_SEA || t == TERRAIN_LAKE {
                continue;
            }
            let step = if t == TERRAIN_MOUNTAIN {
                cost * 3
            } else {
                cost
            };
            let ni = (nx - x0) + (ny - y0) * bw;
            let ng = cur_g + step;
            if ng < g_score[ni] {
                g_score[ni] = ng;
                came_from[ni] = cur as u32;
                heap.push(Reverse((ng + heuristic(nx, ny, gx, gy), ni as u32)));
            }
        }
    }
    None
}

/// 八方向距离启发(定点,与 DIRS 代价一致,可采纳)。
fn heuristic(x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
    let dx = x0.abs_diff(x1) as u32;
    let dy = y0.abs_diff(y1) as u32;
    10 * dx.max(dy) + 4 * dx.min(dy)
}

fn reconstruct(
    came_from: &[u32],
    goal_i: usize,
    x0: usize,
    y0: usize,
    bw: usize,
) -> Vec<(u16, u16)> {
    let mut path: Vec<(u16, u16)> = Vec::new();
    let mut cur = goal_i;
    loop {
        path.push(((x0 + cur % bw) as u16, (y0 + cur / bw) as u16));
        match came_from[cur] {
            u32::MAX => break,
            prev => cur = prev as usize,
        }
    }
    path.reverse();
    path
}
