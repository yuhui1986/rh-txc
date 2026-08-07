//! A* 寻路 WASM 接口 —— 区域局部 flags 方案(M4-T0,设计 §4.2 / §4.2.1)。
//!
//! 与全图扁平 flags 不同,调用方只传搜索区域(最小包围盒外扩 + clamp)内
//! bit0 的行主序 packed 数组;典型数据量从 ~3MB 降至 32~115KB。

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use wasm_bindgen::prelude::*;

/// 节点展开上限:超限立即返回错误(防全图失控搜索)。
pub const NODE_EXPANSION_LIMIT: usize = 200_000;

/// 直行(4 方向)代价。
const COST_STRAIGHT: u32 = 10;
/// 对角(4 方向)代价。
const COST_DIAGONAL: u32 = 14;

/// 寻路错误(JsError 消息源)。
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("flags_data length mismatch: expected {expected} (region_w * region_h), got {actual}")]
    InvalidFlagsLength { expected: usize, actual: usize },

    #[error("{which} point ({x},{y}) is outside the search region")]
    OutOfRegion { which: &'static str, x: u16, y: u16 },

    #[error("{which} point ({x},{y}) tile is blocked (flags bit0 = 0)")]
    EndpointBlocked { which: &'static str, x: u16, y: u16 },

    #[error("node expansion limit exceeded ({limit})")]
    NodeLimitExceeded { limit: usize },

    #[error("search reached region boundary without finding the end; expand the region and retry")]
    BoundaryReached,

    #[error("no path found")]
    NoPath,
}

/// open 表节点:按 f = g + h 最小弹出,同 f 时 h 小者优先(更靠近终点)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeapNode {
    f: u32,
    h: u32,
    idx: u32,
}

impl Ord for HeapNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap 是最大堆,反转比较序得到 f 最小优先。
        other.f.cmp(&self.f).then_with(|| other.h.cmp(&self.h))
    }
}

impl PartialOrd for HeapNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// octile 定点距离启发(对 8 邻域 10/14 代价 admissible + consistent):
/// h = 10 * (dx + dy) + 4 * min(dx, dy)。
fn octile(x0: u32, y0: u32, x1: u32, y1: u32) -> u32 {
    let dx = x0.abs_diff(x1);
    let dy = y0.abs_diff(y1);
    COST_STRAIGHT * (dx + dy) + 4 * dx.min(dy)
}

/// A* 寻路核心(纯 Rust,供 WASM 包装与原生测试复用)。
///
/// 参数含义与契约见 §4.2:`region_*` 为全图坐标的搜索区域,
/// `flags_data` 长度必须恰为 `region_w * region_h`,bit0=1 可通行。
///
/// 返回平坦坐标数组 `[x0, y0, x1, y1, ...]`(全图坐标,含起终点)。
#[allow(clippy::too_many_arguments)] // signature locked by M4/M5 API contract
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
) -> Result<Vec<u16>, PathError> {
    let rw = usize::from(region_w);
    let rh = usize::from(region_h);
    let expected = rw * rh;
    if flags_data.len() != expected {
        return Err(PathError::InvalidFlagsLength {
            expected,
            actual: flags_data.len(),
        });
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

    let sx = usize::from(start_x - region_x);
    let sy = usize::from(start_y - region_y);
    let ex = usize::from(end_x - region_x);
    let ey = usize::from(end_y - region_y);
    let idx_of = |x: usize, y: usize| y * rw + x;

    let walkable = |idx: usize| flags_data[idx] & 0x01 == 1;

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

    // visited/closed:bitset(大小 = region_w * region_h)。
    let mut closed = vec![0u8; expected.div_ceil(8)];
    let is_closed = |closed: &[u8], idx: usize| closed[idx >> 3] & (1 << (idx & 7)) != 0;

    let mut g_score = vec![u32::MAX; expected];
    let mut came_from = vec![u32::MAX; expected];
    let mut open: BinaryHeap<HeapNode> = BinaryHeap::new();

    g_score[start_idx] = 0;
    let h0 = octile(sx as u32, sy as u32, ex as u32, ey as u32);
    open.push(HeapNode {
        f: h0,
        h: h0,
        idx: start_idx as u32,
    });

    let mut expansions: usize = 0;
    let mut boundary_touched = false;

    // 8 邻域:(dx, dy)。
    const NEIGHBORS: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];

    while let Some(node) = open.pop() {
        let idx = node.idx as usize;
        if is_closed(&closed, idx) {
            continue;
        }

        expansions += 1;
        if expansions > NODE_EXPANSION_LIMIT {
            return Err(PathError::NodeLimitExceeded {
                limit: NODE_EXPANSION_LIMIT,
            });
        }

        if idx == end_idx {
            // 回溯重建路径(came_from 链),转全图坐标。
            let mut rev: Vec<usize> = Vec::new();
            let mut cur = end_idx;
            loop {
                rev.push(cur);
                if cur == start_idx {
                    break;
                }
                cur = came_from[cur] as usize;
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

        closed[idx >> 3] |= 1 << (idx & 7);

        let lx = idx % rw;
        let ly = idx / rw;
        if lx == 0 || ly == 0 || lx == rw - 1 || ly == rh - 1 {
            boundary_touched = true;
        }

        let g = g_score[idx];
        for &(dx, dy) in &NEIGHBORS {
            let nx = lx as i32 + dx;
            let ny = ly as i32 + dy;
            if nx < 0 || ny < 0 || nx >= rw as i32 || ny >= rh as i32 {
                continue; // 区域外不可达(边界重试由客户端负责,§4.2.1)
            }
            let nx = nx as usize;
            let ny = ny as usize;
            let nidx = idx_of(nx, ny);
            if is_closed(&closed, nidx) || !walkable(nidx) {
                continue;
            }
            if dx != 0 && dy != 0 {
                // 禁 corner-cutting:对角移动要求两个直行邻格均可通行。
                let straight_a = idx_of((lx as i32 + dx) as usize, ly);
                let straight_b = idx_of(lx, (ly as i32 + dy) as usize);
                if !walkable(straight_a) || !walkable(straight_b) {
                    continue;
                }
            }
            let cost = if dx != 0 && dy != 0 {
                COST_DIAGONAL
            } else {
                COST_STRAIGHT
            };
            let ng = g + cost;
            if ng < g_score[nidx] {
                g_score[nidx] = ng;
                came_from[nidx] = idx as u32;
                let h = octile(nx as u32, ny as u32, ex as u32, ey as u32);
                open.push(HeapNode {
                    f: ng + h,
                    h,
                    idx: nidx as u32,
                });
            }
        }
    }

    if boundary_touched {
        Err(PathError::BoundaryReached)
    } else {
        Err(PathError::NoPath)
    }
}

/// A* 寻路 WASM 入口(区域局部 flags 方案,契约见 §4.2 文档注释)。
///
/// 返回平坦数组 `[x0, y0, x1, y1, ...]`(含起终点,全图坐标);
/// 无解、起终点越界/阻挡、区域边界触达、节点超限时返回 JsError。
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn wasm_find_path(
    region_x: u16,
    region_y: u16,
    region_w: u16,
    region_h: u16,
    flags_data: &[u8],
    start_x: u16,
    start_y: u16,
    end_x: u16,
    end_y: u16,
) -> Result<Vec<u16>, JsError> {
    find_path_region(
        region_x, region_y, region_w, region_h, flags_data, start_x, start_y, end_x, end_y,
    )
    .map_err(|e| JsError::new(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全通行区域 flags。
    fn open_flags(w: usize, h: usize) -> Vec<u8> {
        vec![1u8; w * h]
    }

    fn path_points(path: &[u16]) -> Vec<(u16, u16)> {
        path.chunks_exact(2).map(|c| (c[0], c[1])).collect()
    }

    #[test]
    fn wasm_find_path_straight() {
        // 无障碍 16x8 区域,水平直线。
        let flags = open_flags(16, 8);
        let path = find_path_region(0, 0, 16, 8, &flags, 0, 3, 15, 3).expect("path");
        let pts = path_points(&path);
        assert_eq!(pts.first().copied(), Some((0, 3)));
        assert_eq!(pts.last().copied(), Some((15, 3)));
        assert_eq!(pts.len(), 16);
        for (i, &(x, y)) in pts.iter().enumerate() {
            assert_eq!((x, y), (i as u16, 3), "straight line expected");
        }

        // 对角直线(每步 14)。
        let path = find_path_region(0, 0, 16, 8, &flags, 1, 0, 8, 7).expect("path");
        let pts = path_points(&path);
        assert_eq!(pts.len(), 8);
        for (i, &(x, y)) in pts.iter().enumerate() {
            assert_eq!((x, y), ((i + 1) as u16, i as u16));
        }
    }

    #[test]
    fn wasm_find_path_blocked() {
        // 11x11 区域,中部竖墙 x=5,仅在 y=9 留缺口 -> 必须绕行。
        let w = 11usize;
        let h = 11usize;
        let mut flags = open_flags(w, h);
        for y in 0..h {
            if y != 9 {
                flags[5 + y * w] = 0;
            }
        }
        let path = find_path_region(0, 0, w as u16, h as u16, &flags, 1, 1, 9, 1).expect("path");
        let pts = path_points(&path);
        assert_eq!(pts.first().copied(), Some((1, 1)));
        assert_eq!(pts.last().copied(), Some((9, 1)));
        // 绕行:路径必然到达 y=9 的缺口,长度远大于直线 9 步。
        assert!(pts.iter().any(|&(_, y)| y == 9));
        assert!(pts.len() > 9);
        // 路径不得穿过墙体(x=5 且 y!=9 的 tile)。
        for &(x, y) in &pts {
            assert!(x != 5 || y == 9, "path crosses wall at ({x},{y})");
        }
        // 相邻步必须合法(切比雪夫距离 1)。
        for pair in pts.windows(2) {
            let (x0, y0) = pair[0];
            let (x1, y1) = pair[1];
            assert!(x0.abs_diff(x1) <= 1 && y0.abs_diff(y1) <= 1);
        }
    }

    #[test]
    fn wasm_find_path_region_boundary() {
        // 4x4 区域,竖墙 x=2 无缺口:区域内无解但搜索可到达区域边界
        // -> BoundaryReached(客户端据此扩大区域重试,§4.2.1)。
        let w = 4usize;
        let h = 4usize;
        let mut flags = open_flags(w, h);
        for y in 0..h {
            flags[2 + y * w] = 0;
        }
        let err = find_path_region(0, 0, w as u16, h as u16, &flags, 0, 0, 3, 3).unwrap_err();
        assert_eq!(err, PathError::BoundaryReached);

        // 对照:同一堵墙,但缺口在区域内(y=2 放行) -> 正常找到路径。
        flags[2 + 2 * w] = 1;
        let path = find_path_region(0, 0, w as u16, h as u16, &flags, 0, 0, 3, 3).expect("path");
        let pts: Vec<(u16, u16)> = path.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        assert_eq!(pts.first().copied(), Some((0, 0)));
        assert_eq!(pts.last().copied(), Some((3, 3)));
        assert!(pts.contains(&(2, 2)));
    }

    #[test]
    fn wasm_find_path_no_path_sealed() {
        // 明确 NoPath:墙把区域切成两半且墙贴住区域上下边界,起点侧不触边界以外无解。
        // 5x3:墙 x=2 贯穿 y=0..2,起点侧列 x=0..1 全部可达 -> 仍触边界。
        // 因此用 1x1 连通分量:起点 (2,2),四周 8 邻域全阻挡,终点 (0,0)。
        let w = 5usize;
        let h = 5usize;
        let mut flags = vec![1u8; w * h];
        for &(nx, ny) in &[
            (1usize, 1usize),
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
        let err = find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 0, 0).unwrap_err();
        assert_eq!(err, PathError::NoPath);
    }

    #[test]
    fn wasm_find_path_node_limit() {
        // 512x512 全通行(262144 tile),终点被墙环围死:
        // 连通分量 ~262k > 上限 200_000 -> NodeLimitExceeded。
        let w = 512usize;
        let h = 512usize;
        let mut flags = open_flags(w, h);
        let (ex, ey) = (400usize, 400usize);
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = (ex as i32 + dx) as usize;
                let ny = (ey as i32 + dy) as usize;
                flags[nx + ny * w] = 0;
            }
        }
        let err = find_path_region(0, 0, w as u16, h as u16, &flags, 0, 0, ex as u16, ey as u16)
            .unwrap_err();
        assert_eq!(
            err,
            PathError::NodeLimitExceeded {
                limit: NODE_EXPANSION_LIMIT
            }
        );
    }

    #[test]
    fn wasm_find_path_corner_cutting() {
        // 7x7 区域:起点 (2,2) 的 8 邻域中除对角 (3,3) 外全部阻挡。
        // 若允许 corner-cutting 则一步可达 (3,3);规格禁止 -> 起点被封死,无解。
        let w = 7usize;
        let h = 7usize;
        let mut flags = open_flags(w, h);
        for &(bx, by) in &[
            (1usize, 1usize),
            (2, 1),
            (3, 1),
            (1, 2),
            (3, 2),
            (1, 3),
            (2, 3),
        ] {
            flags[bx + by * w] = 0;
        }
        let err = find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 5, 5).unwrap_err();
        assert_eq!(err, PathError::NoPath);

        // 对照:放开一个直行邻格 (2,3) -> 对角仍禁止,但存在正交绕行路径。
        flags[2 + 3 * w] = 1;
        let path = find_path_region(0, 0, w as u16, h as u16, &flags, 2, 2, 3, 3).expect("path");
        assert_eq!(path_points(&path), vec![(2, 2), (2, 3), (3, 3)]);

        // 单侧阻挡同样禁止对角(任一不可通行即禁行) -> 绕行 (0,1)。
        let mut flags = vec![1u8; 4];
        flags[1] = 0; // 仅 (1,0) 阻挡,(0,1) 通行
        let path = find_path_region(0, 0, 2, 2, &flags, 0, 0, 1, 1).expect("path");
        assert_eq!(path_points(&path), vec![(0, 0), (0, 1), (1, 1)]);

        // 两侧均通行时允许对角(14 < 2*10,对角为最优路径)。
        let flags = vec![1u8; 4];
        let path = find_path_region(0, 0, 2, 2, &flags, 0, 0, 1, 1).expect("path");
        assert_eq!(path_points(&path), vec![(0, 0), (1, 1)]);
    }

    #[test]
    fn wasm_find_path_out_of_region_and_args() {
        let flags = open_flags(4, 4);
        // 起点越界。
        let err = find_path_region(0, 0, 4, 4, &flags, 4, 0, 2, 2).unwrap_err();
        assert_eq!(
            err,
            PathError::OutOfRegion {
                which: "start",
                x: 4,
                y: 0
            }
        );
        // 终点越界。
        let err = find_path_region(0, 0, 4, 4, &flags, 0, 0, 0, 9).unwrap_err();
        assert_eq!(
            err,
            PathError::OutOfRegion {
                which: "end",
                x: 0,
                y: 9
            }
        );
        // flags 长度不匹配。
        let err = find_path_region(0, 0, 4, 4, &flags[..15], 0, 0, 2, 2).unwrap_err();
        assert_eq!(
            err,
            PathError::InvalidFlagsLength {
                expected: 16,
                actual: 15
            }
        );
        // 终点阻挡。
        let mut blocked = open_flags(4, 4);
        blocked[2 + 2 * 4] = 0;
        let err = find_path_region(0, 0, 4, 4, &blocked, 0, 0, 2, 2).unwrap_err();
        assert_eq!(
            err,
            PathError::EndpointBlocked {
                which: "end",
                x: 2,
                y: 2
            }
        );
        // 起点==终点。
        let path = find_path_region(0, 0, 4, 4, &flags, 1, 1, 1, 1).expect("path");
        assert_eq!(path, vec![1, 1]);
        // 区域偏移(全图坐标 <-> 局部坐标换算)。
        let path = find_path_region(100, 200, 4, 4, &flags, 100, 200, 103, 203).expect("path");
        let pts = path_points(&path);
        assert_eq!(pts.first().copied(), Some((100, 200)));
        assert_eq!(pts.last().copied(), Some((103, 203)));
        assert_eq!(pts.len(), 4);
    }
}
