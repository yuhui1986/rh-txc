//! A* 寻路 WASM 接口 -- 区域局部 flags 方案(M4-T0,设计 4.2 / 4.2.1)。
//!
//! M9 扩展:当 terrain_data/feature_data 非空时,边代价使用
//! compute_move_cost 计算实际地形移速,passability 扩展为 bit0|bit2。

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use wasm_bindgen::prelude::*;

use crate::move_cost;

/// 节点展开上限。
pub const NODE_EXPANSION_LIMIT: usize = 200_000;

const COST_STRAIGHT: u32 = 10;
const COST_DIAGONAL: u32 = 14;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("flags_data length mismatch: expected {expected} (region_w * region_h), got {actual}")]
    InvalidFlagsLength { expected: usize, actual: usize },
    #[error("terrain_data length mismatch: expected {expected}, got {actual}")]
    InvalidTerrainLength { expected: usize, actual: usize },
    #[error("feature_data length mismatch: expected {expected}, got {actual}")]
    InvalidFeatureLength { expected: usize, actual: usize },
    #[error("{which} point ({x},{y}) is outside the search region")]
    OutOfRegion { which: &'static str, x: u16, y: u16 },
    #[error("{which} point ({x},{y}) tile is blocked (flags bit0|bit2 = 0)")]
    EndpointBlocked { which: &'static str, x: u16, y: u16 },
    #[error("node expansion limit exceeded ({limit})")]
    NodeLimitExceeded { limit: usize },
    #[error("search reached region boundary without finding the end; expand the region and retry")]
    BoundaryReached,
    #[error("no path found")]
    NoPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeapNode {
    f: u32,
    h: u32,
    g: u32,
    idx: usize,
}

impl Ord for HeapNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .cmp(&self.f)
            .then_with(|| other.h.cmp(&self.h))
            .then_with(|| other.g.cmp(&self.g))
    }
}

impl PartialOrd for HeapNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn octile(x0: u32, y0: u32, x1: u32, y1: u32) -> u32 {
    let dx = x0.abs_diff(x1);
    let dy = y0.abs_diff(y1);
    COST_STRAIGHT * (dx + dy) + 4 * dx.min(dy)
}

fn min_move_cost_in_region(terrain_data: &[u8], feature_data: &[u8]) -> u32 {
    let mut min = u32::MAX;
    for (&t, &f) in terrain_data.iter().zip(feature_data.iter()) {
        let c = move_cost::compute_move_cost(t, f);
        if c > 0 && (c as u32) < min {
            min = c as u32;
        }
    }
    if min == u32::MAX {
        1
    } else {
        min
    }
}

fn move_cost_octile(x0: u32, y0: u32, x1: u32, y1: u32, cmin: u32) -> u32 {
    octile(x0, y0, x1, y1) * cmin / 10
}

fn is_passable(flags: u8) -> bool {
    flags & move_cost::FLAG_PASS_MASK != 0
}

#[allow(clippy::too_many_arguments)]
pub fn find_path_region(
    region_x: u16,
    region_y: u16,
    region_w: u16,
    region_h: u16,
    flags_data: &[u8],
    start_x: u16,
    start_y: u16,
    end_x: u16,
    end_y: u16,
    terrain_data: &[u8],
    feature_data: &[u8],
) -> Result<Vec<u16>, PathError> {
    let rw = region_w as usize;
    let rh = region_h as usize;
    let expected = rw * rh;
    if flags_data.len() != expected {
        return Err(PathError::InvalidFlagsLength {
            expected,
            actual: flags_data.len(),
        });
    }
    let use_move_cost = !terrain_data.is_empty() && !feature_data.is_empty();
    if use_move_cost {
        if terrain_data.len() != expected {
            return Err(PathError::InvalidTerrainLength {
                expected,
                actual: terrain_data.len(),
            });
        }
        if feature_data.len() != expected {
            return Err(PathError::InvalidFeatureLength {
                expected,
                actual: feature_data.len(),
            });
        }
    }

    let in_region = |x: u16, y: u16| -> bool {
        x >= region_x && x < region_x + region_w && y >= region_y && y < region_y + region_h
    };
    if !in_region(start_x, start_y) {
        return Err(PathError::OutOfRegion {
            which: "start",
            x: start_x,
            y: start_y,
        });
    }
    if !in_region(end_x, end_y) {
        return Err(PathError::OutOfRegion {
            which: "end",
            x: end_x,
            y: end_y,
        });
    }

    let sx = (start_x - region_x) as usize;
    let sy = (start_y - region_y) as usize;
    let ex = (end_x - region_x) as usize;
    let ey = (end_y - region_y) as usize;
    let idx_of = |x: usize, y: usize| y * rw + x;
    let walkable = |idx: usize| is_passable(flags_data[idx]);

    let start_idx = idx_of(sx, sy);
    let end_idx = idx_of(ex, ey);
    if !walkable(start_idx) {
        return Err(PathError::EndpointBlocked {
            which: "start",
            x: start_x,
            y: start_y,
        });
    }
    if !walkable(end_idx) {
        return Err(PathError::EndpointBlocked {
            which: "end",
            x: end_x,
            y: end_y,
        });
    }
    if start_idx == end_idx {
        return Ok(vec![start_x, start_y]);
    }

    let cmin = if use_move_cost {
        min_move_cost_in_region(terrain_data, feature_data)
    } else {
        10
    };

    let mut closed = vec![0u8; expected.div_ceil(8)];
    let is_closed = |closed: &[u8], idx: usize| closed[idx >> 3] & (1 << (idx & 7)) != 0;
    let mut g_score = vec![u32::MAX; expected];
    let mut came_from = vec![usize::MAX; expected];
    let mut open: BinaryHeap<HeapNode> = BinaryHeap::new();

    g_score[start_idx] = 0;
    let h0 = if use_move_cost {
        move_cost_octile(sx as u32, sy as u32, ex as u32, ey as u32, cmin)
    } else {
        octile(sx as u32, sy as u32, ex as u32, ey as u32)
    };
    open.push(HeapNode {
        f: h0,
        h: h0,
        g: 0,
        idx: start_idx,
    });

    let mut expansions: usize = 0;
    const DIRS: [(i32, i32, bool); 8] = [
        (-1, 0, false),
        (1, 0, false),
        (0, -1, false),
        (0, 1, false),
        (-1, -1, true),
        (1, -1, true),
        (-1, 1, true),
        (1, 1, true),
    ];

    while let Some(node) = open.pop() {
        let idx = node.idx;
        if is_closed(&closed, idx) {
            continue;
        }
        closed[idx >> 3] |= 1 << (idx & 7);

        if idx == end_idx {
            let mut rev: Vec<usize> = Vec::new();
            let mut cur = end_idx;
            loop {
                rev.push(cur);
                if cur == start_idx {
                    break;
                }
                cur = came_from[cur];
            }
            rev.reverse();
            let mut out = Vec::with_capacity(rev.len() * 2);
            for i in rev {
                let lx = (i % rw) as u16;
                let ly = (i / rw) as u16;
                out.push(region_x + lx);
                out.push(region_y + ly);
            }
            return Ok(out);
        }

        expansions += 1;
        if expansions > NODE_EXPANSION_LIMIT {
            return Err(PathError::NodeLimitExceeded {
                limit: NODE_EXPANSION_LIMIT,
            });
        }

        let cx = idx % rw;
        let cy = idx / rw;
        for &(ddx, ddy, diag) in &DIRS {
            let nx_i = cx as i32 + ddx;
            let ny_i = cy as i32 + ddy;
            if nx_i < 0 || ny_i < 0 || nx_i >= rw as i32 || ny_i >= rh as i32 {
                continue;
            }
            let nx = nx_i as usize;
            let ny = ny_i as usize;
            if diag && (!walkable(idx_of(cx, ny)) || !walkable(idx_of(nx, cy))) {
                continue;
            }
            let nidx = idx_of(nx, ny);
            if is_closed(&closed, nidx) || !walkable(nidx) {
                continue;
            }
            let edge = if use_move_cost {
                let mc = move_cost::compute_move_cost(terrain_data[nidx], feature_data[nidx]);
                if mc == 0 {
                    continue;
                }
                let base = mc as u32;
                if diag {
                    base * 14 / 10
                } else {
                    base
                }
            } else if diag {
                COST_DIAGONAL
            } else {
                COST_STRAIGHT
            };
            let new_g = g_score[idx] + edge;
            if new_g < g_score[nidx] {
                g_score[nidx] = new_g;
                came_from[nidx] = idx;
                let h = if use_move_cost {
                    move_cost_octile(nx as u32, ny as u32, ex as u32, ey as u32, cmin)
                } else {
                    octile(nx as u32, ny as u32, ex as u32, ey as u32)
                };
                open.push(HeapNode {
                    f: new_g + h,
                    h,
                    g: new_g,
                    idx: nidx,
                });
            }
        }
    }
    Err(PathError::NoPath)
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn find_path(
    region_x: u16,
    region_y: u16,
    region_w: u16,
    region_h: u16,
    flags_data: &[u8],
    start_x: u16,
    start_y: u16,
    end_x: u16,
    end_y: u16,
    terrain_data: &[u8],
    feature_data: &[u8],
) -> Result<Vec<u16>, JsError> {
    find_path_region(
        region_x,
        region_y,
        region_w,
        region_h,
        flags_data,
        start_x,
        start_y,
        end_x,
        end_y,
        terrain_data,
        feature_data,
    )
    .map_err(|e| JsError::new(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_flags(w: usize, h: usize) -> Vec<u8> {
        vec![1u8; w * h]
    }
    fn path_points(path: &[u16]) -> Vec<(u16, u16)> {
        path.chunks(2).map(|c| (c[0], c[1])).collect()
    }

    #[test]
    fn wasm_find_path_straight() {
        let flags = open_flags(5, 1);
        let p = find_path_region(0, 0, 5, 1, &flags, 0, 0, 4, 0, &[], &[]).unwrap();
        assert_eq!(
            path_points(&p),
            vec![(0, 0), (1, 0), (2, 0), (3, 0), (4, 0)]
        );
    }

    #[test]
    fn wasm_find_path_blocked() {
        let mut flags = open_flags(5, 1);
        flags[1] = 0;
        flags[2] = 0;
        flags[3] = 0;
        assert_eq!(
            find_path_region(0, 0, 5, 1, &flags, 0, 0, 4, 0, &[], &[]).unwrap_err(),
            PathError::NoPath
        );
    }

    #[test]
    fn wasm_find_path_region_boundary() {
        let w = 3;
        let h = 3;
        let mut flags = open_flags(w, h);
        flags[2 + w] = 0;
        let p = find_path_region(0, 0, w as u16, h as u16, &flags, 0, 0, 2, 2, &[], &[]).unwrap();
        assert_eq!(path_points(&p).last().copied(), Some((2, 2)));
    }

    #[test]
    fn wasm_find_path_no_path_sealed() {
        let w = 5;
        let h = 5;
        let mut flags = vec![1u8; w * h];
        for &(nx, ny) in &[
            (1, 1),
            (2, 1),
            (3, 1),
            (1, 2),
            (3, 2),
            (1, 3),
            (2, 3),
            (3, 3),
        ] {
            flags[nx + ny * w] = 0;
        }
        assert_eq!(
            find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 0, 0, &[], &[]).unwrap_err(),
            PathError::NoPath
        );
    }

    #[test]
    fn wasm_find_path_node_limit() {
        let w = 512;
        let h = 512;
        let mut flags = open_flags(w, h);
        let (ex, ey) = (400usize, 400usize);
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                flags[(ex as i32 + dx) as usize + (ey as i32 + dy) as usize * w] = 0;
            }
        }
        assert_eq!(
            find_path_region(
                0,
                0,
                w as u16,
                h as u16,
                &flags,
                0,
                0,
                ex as u16,
                ey as u16,
                &[],
                &[]
            )
            .unwrap_err(),
            PathError::NodeLimitExceeded {
                limit: NODE_EXPANSION_LIMIT
            }
        );
    }

    #[test]
    fn wasm_find_path_corner_cutting() {
        let w = 7;
        let h = 7;
        let mut flags = open_flags(w, h);
        for &(bx, by) in &[(1, 1), (2, 1), (3, 1), (1, 2), (3, 2), (1, 3), (2, 3)] {
            flags[bx + by * w] = 0;
        }
        assert_eq!(
            find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 5, 5, &[], &[]).unwrap_err(),
            PathError::NoPath
        );
        flags[2 + 3 * w] = 1;
        let p = find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 3, 3, &[], &[]).unwrap();
        assert_eq!(path_points(&p), vec![(2, 2), (2, 3), (3, 3)]);
        let mut flags2 = vec![1u8; 4];
        flags2[1] = 0;
        let p = find_path_region(0, 0, 2, 2, &flags2, 0, 0, 1, 1, &[], &[]).unwrap();
        assert_eq!(path_points(&p), vec![(0, 0), (0, 1), (1, 1)]);
        let flags3 = vec![1u8; 4];
        let p = find_path_region(0, 0, 2, 2, &flags3, 0, 0, 1, 1, &[], &[]).unwrap();
        assert_eq!(path_points(&p), vec![(0, 0), (1, 1)]);
    }

    #[test]
    fn wasm_find_path_out_of_region_and_args() {
        let flags = open_flags(4, 4);
        assert_eq!(
            find_path_region(0, 0, 4, 4, &flags, 4, 0, 2, 2, &[], &[]).unwrap_err(),
            PathError::OutOfRegion {
                which: "start",
                x: 4,
                y: 0
            }
        );
        assert_eq!(
            find_path_region(0, 0, 4, 4, &flags, 0, 0, 0, 9, &[], &[]).unwrap_err(),
            PathError::OutOfRegion {
                which: "end",
                x: 0,
                y: 9
            }
        );
        assert_eq!(
            find_path_region(0, 0, 4, 4, &flags[..15], 0, 0, 2, 2, &[], &[]).unwrap_err(),
            PathError::InvalidFlagsLength {
                expected: 16,
                actual: 15
            }
        );
        let mut blocked = open_flags(4, 4);
        blocked[2 + 2 * 4] = 0;
        assert_eq!(
            find_path_region(0, 0, 4, 4, &blocked, 0, 0, 2, 2, &[], &[]).unwrap_err(),
            PathError::EndpointBlocked {
                which: "end",
                x: 2,
                y: 2
            }
        );
        let p = find_path_region(0, 0, 4, 4, &flags, 1, 1, 1, 1, &[], &[]).unwrap();
        assert_eq!(p, vec![1, 1]);
        let p = find_path_region(100, 200, 4, 4, &flags, 100, 200, 103, 203, &[], &[]).unwrap();
        let pts = path_points(&p);
        assert_eq!(pts.first(), Some(&(100, 200)));
        assert_eq!(pts.last(), Some(&(103, 203)));
        assert_eq!(pts.len(), 4);
    }

    #[test]
    fn pathfinding_uses_move_cost() {
        let w = 5;
        let h = 3;
        let flags = open_flags(w, h);
        let mut terrain = vec![0u8; w * h];
        for row in 0..h {
            terrain[row * w] = 1;
            terrain[1 + row * w] = 6;
            terrain[2 + row * w] = 0;
            terrain[3 + row * w] = 0;
            terrain[4 + row * w] = 1;
        }
        let feature = vec![0u8; w * h];
        let p = find_path_region(
            0, 0, w as u16, h as u16, &flags, 0, 1, 4, 1, &terrain, &feature,
        )
        .unwrap();
        let pts = path_points(&p);
        assert_eq!(pts.first(), Some(&(0, 1)));
        assert_eq!(pts.last(), Some(&(4, 1)));
        assert!(pts.len() >= 5);
        for &(x, y) in &pts {
            let t = terrain[x as usize + y as usize * w];
            assert!(move_cost::compute_move_cost(t, 0) > 0);
        }
    }

    #[test]
    fn pathfinding_avoids_impassable_terrain() {
        let flags = open_flags(3, 1);
        let mut terrain = vec![0u8; 3];
        terrain[1] = 2;
        let feature = vec![0u8; 3];
        assert_eq!(
            find_path_region(0, 0, 3, 1, &flags, 0, 0, 2, 0, &terrain, &feature).unwrap_err(),
            PathError::NoPath
        );
    }

    #[test]
    fn pathfinding_respects_flag_bit2_dynamic_passable() {
        let flags = vec![move_cost::FLAG_DYNAMIC_PASSABLE; 3];
        let terrain = vec![0u8; 3];
        let feature = vec![0u8; 3];
        let p = find_path_region(0, 0, 3, 1, &flags, 0, 0, 2, 0, &terrain, &feature).unwrap();
        let pts = path_points(&p);
        assert_eq!(pts.first(), Some(&(0, 0)));
        assert_eq!(pts.last(), Some(&(2, 0)));
    }
}
