//! Region integrity checks: per-region connectivity, boundary closure and
//! adjacency (M3-T3).

use std::collections::{BTreeSet, VecDeque};

use super::report::ValidationReport;
use super::ValidationError;

/// Checks every non-zero region id in the grid:
/// - region tiles must form one 4-connected component (error otherwise);
/// - single-tile regions cannot have a closed boundary (warning);
/// - regions without any adjacent region are reported (warning).
pub fn check_regions(
    region: &[u16],
    width: u16,
    height: u16,
    report: &mut ValidationReport,
) -> Result<(), ValidationError> {
    let w = usize::from(width);
    let h = usize::from(height);
    let total = w * h;
    if region.len() < total {
        return Ok(());
    }
    let max_id = region[..total].iter().copied().max().unwrap_or(0);
    if max_id == 0 {
        return Ok(());
    }

    // Bucket tile indices by region id in a single pass.
    let mut by_id: Vec<Vec<usize>> = vec![Vec::new(); usize::from(max_id) + 1];
    for (idx, &rid) in region[..total].iter().enumerate() {
        if rid != 0 {
            by_id[usize::from(rid)].push(idx);
        }
    }

    let mut first_error = None;
    let mut stamp = vec![0u16; total];
    let mut queue = VecDeque::new();
    for (id, tiles) in by_id.iter().enumerate().skip(1) {
        let id_u16 = id as u16;
        if tiles.is_empty() {
            continue;
        }
        if tiles.len() == 1 {
            let tile = tiles[0];
            report.warning(
                "region",
                format!("region {id} consists of a single tile; boundary is not closed"),
                vec![((tile % w) as u16, (tile / w) as u16)],
            );
        }
        // Stamp-style BFS restricted to tiles of this region.
        queue.clear();
        queue.push_back(tiles[0]);
        stamp[tiles[0]] = id_u16;
        let mut reached = 0usize;
        while let Some(idx) = queue.pop_front() {
            reached += 1;
            let x = (idx % w) as i32;
            let y = (idx / w) as i32;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let nidx = ny as usize * w + nx as usize;
                if stamp[nidx] != id_u16 && region[nidx] == id_u16 {
                    stamp[nidx] = id_u16;
                    queue.push_back(nidx);
                }
            }
        }
        if reached < tiles.len() {
            let sample: Vec<(u16, u16)> = tiles
                .iter()
                .take(8)
                .map(|&tile| ((tile % w) as u16, (tile / w) as u16))
                .collect();
            report.error(
                "region",
                format!(
                    "region {id} is split: {reached}/{} tiles connected",
                    tiles.len()
                ),
                sample,
            );
            if first_error.is_none() {
                first_error = Some(ValidationError::RegionNotConnected {
                    region_id: id_u16,
                    tile_count: tiles.len(),
                });
            }
        }
    }

    // Adjacency from right/down neighbour scans.
    let mut neighbors: Vec<BTreeSet<u16>> = vec![BTreeSet::new(); usize::from(max_id) + 1];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let rid = region[idx];
            if rid == 0 {
                continue;
            }
            if x + 1 < w {
                let other = region[idx + 1];
                if other != 0 && other != rid {
                    neighbors[usize::from(rid)].insert(other);
                    neighbors[usize::from(other)].insert(rid);
                }
            }
            if y + 1 < h {
                let other = region[idx + w];
                if other != 0 && other != rid {
                    neighbors[usize::from(rid)].insert(other);
                    neighbors[usize::from(other)].insert(rid);
                }
            }
        }
    }
    for (id, tiles) in by_id.iter().enumerate().skip(1) {
        if !tiles.is_empty() && neighbors[id].is_empty() {
            report.warning(
                "region",
                format!("region {id} has no adjacent regions"),
                Vec::new(),
            );
        }
    }

    match first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}
