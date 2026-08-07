//! Whole-map connectivity check based on passable terrain (M3-T3).
//!
//! All region tiles must belong to one connected passable component.
//! Isolated passable islands without any region tile are decorative and
//! are ignored.

use std::collections::VecDeque;

use super::report::{MapStats, ValidationReport};
use super::ValidationError;
use crate::gen::terrain::is_walkable_terrain;

/// Terrain display names indexed by terrain value.
pub const TERRAIN_NAMES: [&str; 8] = [
    "plain", "forest", "mountain", "river", "lake", "sea", "road", "sand",
];

/// Returns `true` when a tile can be traversed on foot.
///
/// Sea, lakes and mountains block movement. Rivers are fordable; roads,
/// fords and passes are walkable variants of other tiles.
pub fn is_passable(terrain: u8) -> bool {
    is_walkable_terrain(terrain)
}

/// Computes map statistics consumed by the validation report.
pub fn compute_stats(terrain: &[u8], region: &[u16], entity_count: usize) -> MapStats {
    let mut counts = [0u64; TERRAIN_NAMES.len()];
    let mut passable = 0u64;
    for &tile in terrain {
        if let Some(count) = counts.get_mut(usize::from(tile)) {
            *count += 1;
        }
        if is_passable(tile) {
            passable += 1;
        }
    }
    let terrain_counts = counts
        .into_iter()
        .enumerate()
        .map(|(idx, count)| (TERRAIN_NAMES[idx].to_string(), count))
        .collect();
    let region_count = region.iter().copied().max().unwrap_or(0);
    let total = terrain.len() as u64;
    let passable_ratio = if total == 0 {
        0.0
    } else {
        passable as f64 / total as f64
    };
    MapStats {
        total_tiles: total,
        terrain_counts,
        region_count,
        entity_count,
        passable_ratio,
    }
}

/// Verifies that every region tile is reachable from the first region tile
/// through passable terrain.
///
/// Isolated passable components that contain region tiles are recorded as
/// report errors and summed into [`ValidationError::NotConnected`].
pub fn check_connectivity(
    terrain: &[u8],
    region: &[u16],
    width: u16,
    height: u16,
    report: &mut ValidationReport,
) -> Result<(), ValidationError> {
    let w = usize::from(width);
    let h = usize::from(height);
    let total = w * h;
    if terrain.len() < total || region.len() < total {
        return Ok(());
    }
    let anchor = match (0..total).find(|&idx| region[idx] != 0) {
        Some(idx) => idx,
        None => return Ok(()),
    };
    let mut seen = vec![false; total];
    let mut queue = VecDeque::new();
    let mut scratch = Vec::new();
    flood(terrain, w, h, anchor, &mut seen, &mut queue, &mut scratch);

    let mut isolated_count = 0usize;
    let mut idx = 0usize;
    while idx < total {
        if seen[idx] || !is_passable(terrain[idx]) {
            idx += 1;
            continue;
        }
        flood(terrain, w, h, idx, &mut seen, &mut queue, &mut scratch);
        if scratch.iter().any(|&tile| region[tile] != 0) {
            isolated_count += 1;
            let sample: Vec<(u16, u16)> = scratch
                .iter()
                .take(8)
                .map(|&tile| ((tile % w) as u16, (tile / w) as u16))
                .collect();
            report.error(
                "connectivity",
                format!(
                    "isolated passable component #{isolated_count} contains region tiles; not reachable from the main region component"
                ),
                sample,
            );
        }
        idx += 1;
    }
    if isolated_count > 0 {
        return Err(ValidationError::NotConnected { isolated_count });
    }
    Ok(())
}

/// BFS over passable tiles from `start`; marks `seen` and records the
/// component tiles into `out` (cleared first).
fn flood(
    terrain: &[u8],
    width: usize,
    height: usize,
    start: usize,
    seen: &mut [bool],
    queue: &mut VecDeque<usize>,
    out: &mut Vec<usize>,
) {
    out.clear();
    queue.clear();
    queue.push_back(start);
    seen[start] = true;
    out.push(start);
    let w = width as i32;
    let h = height as i32;
    while let Some(idx) = queue.pop_front() {
        let x = (idx % width) as i32;
        let y = (idx / width) as i32;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let nidx = ny as usize * width + nx as usize;
            if !seen[nidx] && is_passable(terrain[nidx]) {
                seen[nidx] = true;
                queue.push_back(nidx);
                out.push(nidx);
            }
        }
    }
}
