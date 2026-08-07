//! Entity placement checks: footprint overlap, map bounds and terrain
//! passability (M3-T3).

use std::collections::HashMap;

use super::connectivity::is_passable;
use super::report::ValidationReport;
use super::ValidationError;
use crate::entity::{Entity, EntityKind};

/// Checks entity placement:
/// - footprints must not overlap (error);
/// - footprints outside the map bounds (warning);
/// - footprints on impassable terrain (error);
/// - passes/ferries with fewer than two passable 8-neighbours (warning);
/// - spawn points sharing a tile with another entity (warning).
pub fn check_entities(
    entities: &[Entity],
    terrain: &[u8],
    width: u16,
    height: u16,
    report: &mut ValidationReport,
) -> Result<(), ValidationError> {
    let w = usize::from(width);
    let h = usize::from(height);
    if terrain.len() < w * h {
        return Ok(());
    }
    let mut first_error = None;
    let mut occupied: HashMap<usize, u32> = HashMap::new();

    for entity in entities {
        let mut out_of_bounds = false;
        for &(dx, dy) in &entity.footprint {
            let tx = i32::from(entity.x) + i32::from(dx);
            let ty = i32::from(entity.y) + i32::from(dy);
            if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
                out_of_bounds = true;
                continue;
            }
            let idx = ty as usize * w + tx as usize;
            if let Some(&other_id) = occupied.get(&idx) {
                if other_id != entity.id {
                    report.error(
                        "entity",
                        format!(
                            "entity {} footprint overlaps entity {other_id} at ({tx}, {ty})",
                            entity.id
                        ),
                        vec![(tx as u16, ty as u16)],
                    );
                    if first_error.is_none() {
                        first_error = Some(ValidationError::EntityOverlap {
                            entity_id: entity.id,
                            other_id,
                        });
                    }
                }
            } else {
                occupied.insert(idx, entity.id);
            }
            if !is_passable(terrain[idx]) {
                report.error(
                    "entity",
                    format!(
                        "entity {} placed on impassable terrain at ({tx}, {ty})",
                        entity.id
                    ),
                    vec![(tx as u16, ty as u16)],
                );
                if first_error.is_none() {
                    first_error = Some(ValidationError::EntityOnImpassable {
                        entity_id: entity.id,
                        x: tx as u16,
                        y: ty as u16,
                    });
                }
            }
        }
        if out_of_bounds {
            report.warning(
                "entity",
                format!("entity {} footprint exceeds map bounds", entity.id),
                Vec::new(),
            );
        }
        match entity.kind {
            EntityKind::Pass | EntityKind::Ferry => {
                if passable_neighbor_count(terrain, w, h, entity.x, entity.y) < 2 {
                    report.warning(
                        "entity",
                        format!(
                            "entity {} (pass/ferry) has fewer than two passable 8-neighbours",
                            entity.id
                        ),
                        vec![(entity.x, entity.y)],
                    );
                }
            }
            EntityKind::Spawn => {
                let crowded = entities.iter().any(|other| {
                    other.id != entity.id && other.x == entity.x && other.y == entity.y
                });
                if crowded {
                    report.warning(
                        "entity",
                        format!("spawn {} sits within one tile of another entity", entity.id),
                        vec![(entity.x, entity.y)],
                    );
                }
            }
            _ => {}
        }
    }
    match first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/// Counts passable tiles in the 8-neighbourhood of `(x, y)`.
fn passable_neighbor_count(terrain: &[u8], width: usize, height: usize, x: u16, y: u16) -> usize {
    let mut count = 0usize;
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = i32::from(x) + dx;
            let ny = i32::from(y) + dy;
            if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                continue;
            }
            if is_passable(terrain[ny as usize * width + nx as usize]) {
                count += 1;
            }
        }
    }
    count
}
