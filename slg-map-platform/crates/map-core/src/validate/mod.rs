//! Map validation pipeline (M3-T3).
//!
//! Four checks run over the whole map:
//! 1. connectivity: all region tiles in one passable component;
//! 2. regions: per-region connectivity, boundary and adjacency;
//! 3. resources: resource density and high-level coverage;
//! 4. entities: footprint overlap, bounds and terrain passability.
//!
//! Hard failures surface as [`ValidationError`] values; the full findings
//! (including warnings) live in [`ValidationReport`].

mod connectivity;
mod entity_check;
mod region_check;
mod report;
mod resource_check;

pub use self::report::{
    MapStats, ValidationIssue, ValidationReport, SEVERITY_ERROR, SEVERITY_WARNING,
};
pub use connectivity::{compute_stats, is_passable};

use crate::chunk::{Chunk, TILES_PER_CHUNK};
use crate::entity::{Entity, Region};
use crate::CHUNK_SIZE;

/// Validation failures with machine-readable variants (M3 5.3).
#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    /// The passable graph is split; region tiles exist outside the main
    /// connected component.
    #[error("map is not fully connected: {isolated_count} isolated passable regions")]
    NotConnected { isolated_count: usize },

    /// A region boundary cannot be closed.
    #[error("region {region_id} boundary is not closed")]
    RegionBoundaryOpen { region_id: u16 },

    /// Two entity footprints claim the same tile.
    #[error("entity {entity_id} footprint overlaps with entity {other_id}")]
    EntityOverlap { entity_id: u32, other_id: u32 },

    /// An entity footprint covers impassable terrain.
    #[error("entity {entity_id} placed on impassable terrain at ({x}, {y})")]
    EntityOnImpassable { entity_id: u32, x: u16, y: u16 },

    /// A region consists of multiple disconnected components.
    #[error("region {region_id} is not connected ({tile_count} tiles)")]
    RegionNotConnected { region_id: u16, tile_count: usize },
}

/// Validates a full map (chunks + entities + region metadata).
///
/// Returns `Err` for structural failures (connectivity, region integrity,
/// entity placement). Resource issues only surface through
/// [`ValidationReport::errors`] with `passed == false`.
pub fn validate_map(
    chunks: &[Box<Chunk>],
    entities: &[Entity],
    _regions: &[Region],
    width: u16,
    height: u16,
) -> Result<ValidationReport, ValidationError> {
    let terrain = grid_field(chunks, width, height, |chunk| &chunk.terrain);
    let region = grid_field(chunks, width, height, |chunk| &chunk.region);
    let resource = grid_field(chunks, width, height, |chunk| &chunk.resource);
    let level = grid_field(chunks, width, height, |chunk| &chunk.level);

    let mut report = ValidationReport::new();
    let mut first_error: Option<ValidationError> = None;

    if let Err(err) =
        connectivity::check_connectivity(&terrain, &region, width, height, &mut report)
    {
        first_error = Some(err);
    }
    if let Err(err) = region_check::check_regions(&region, width, height, &mut report) {
        if first_error.is_none() {
            first_error = Some(err);
        }
    }
    if let Err(err) = resource_check::check_resources(&resource, &level, width, &mut report) {
        if first_error.is_none() {
            first_error = Some(err);
        }
    }
    if let Err(err) = entity_check::check_entities(entities, &terrain, width, height, &mut report) {
        if first_error.is_none() {
            first_error = Some(err);
        }
    }

    report.stats = compute_stats(&terrain, &region, entities.len());
    report.passed = report.errors.is_empty();

    match first_error {
        Some(err) => Err(err),
        None => Ok(report),
    }
}

/// Builds a row-major grid (stride = width) from a per-chunk SoA field,
/// placing each chunk by its coordinate. Chunks outside the requested
/// dimensions are ignored; missing chunks stay at the default value.
fn grid_field<T: Copy + Default>(
    chunks: &[Box<Chunk>],
    width: u16,
    height: u16,
    pick: impl Fn(&Chunk) -> &[T; TILES_PER_CHUNK],
) -> Vec<T> {
    let cs = usize::from(CHUNK_SIZE);
    let w = usize::from(width);
    let h = usize::from(height);
    let chunks_x = w / cs;
    let chunks_y = h / cs;
    if chunks_x == 0 || chunks_y == 0 {
        return Vec::new();
    }
    let mut grid = vec![T::default(); w * h];
    for chunk in chunks {
        let cx = usize::from(chunk.coord.cx);
        let cy = usize::from(chunk.coord.cy);
        if cx >= chunks_x || cy >= chunks_y {
            continue;
        }
        let field = pick(chunk);
        let base_x = cx * cs;
        let base_y = cy * cs;
        for ly in 0..cs {
            let row = (base_y + ly) * w + base_x;
            grid[row..row + cs].copy_from_slice(&field[ly * cs..(ly + 1) * cs]);
        }
    }
    grid
}
