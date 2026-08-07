//! M3-T3 validation tests (design doc 8.2 + 9-T3).

use std::collections::BTreeMap;

use map_core::chunk::ChunkCoord;
use map_core::entity::{Entity, EntityKind};
use map_core::gen::terrain::TERRAIN_MOUNTAIN;
use map_core::gen::{generate_map, GenConfig};
use map_core::validate::{validate_map, ValidationError};
use map_core::Chunk;

/// Builds an all-plain map of `chunks_x` x `chunks_y` chunks (row-major).
fn plain_map(chunks_x: u16, chunks_y: u16) -> Vec<Box<Chunk>> {
    let mut chunks = Vec::new();
    for cy in 0..chunks_y {
        for cx in 0..chunks_x {
            chunks.push(Chunk::new(ChunkCoord { cx, cy }));
        }
    }
    chunks
}

fn set_tile(chunks: &mut [Box<Chunk>], chunks_x: usize, x: usize, y: usize, terrain: u8) {
    let idx = (y / 64) * chunks_x + x / 64;
    chunks[idx].terrain[(y % 64) * 64 + x % 64] = terrain;
}

fn set_region(chunks: &mut [Box<Chunk>], chunks_x: usize, x: usize, y: usize, region: u16) {
    let idx = (y / 64) * chunks_x + x / 64;
    chunks[idx].region[(y % 64) * 64 + x % 64] = region;
}

fn entity(id: u32, kind: EntityKind, x: u16, y: u16, footprint: Vec<(i8, i8)>) -> Entity {
    Entity {
        id,
        kind,
        x,
        y,
        footprint,
        owner: 0,
        props: BTreeMap::new(),
    }
}

/// The procedurally generated map must pass validation without errors.
#[test]
fn validate_generated_map() {
    let map = generate_map(&GenConfig::default()).expect("generation succeeds");
    let report = validate_map(
        &map.chunks,
        &map.entities,
        &map.regions,
        map.config.width,
        map.config.height,
    )
    .expect("generated map passes validation");
    assert!(report.passed);
    assert!(report.errors.is_empty());
    assert_eq!(report.stats.total_tiles, 2048 * 1536);
    assert_eq!(report.stats.region_count, 8);
    assert_eq!(report.stats.entity_count, map.entities.len());
}

/// A mountain wall splitting the map must produce NotConnected.
#[test]
fn validate_connectivity() {
    let chunks_x = 2usize;
    let mut chunks = plain_map(2, 1);
    for y in 0..64 {
        set_tile(&mut chunks, chunks_x, 64, y, TERRAIN_MOUNTAIN);
    }
    for y in 0..64 {
        for x in 0..64 {
            set_region(&mut chunks, chunks_x, x, y, 1);
        }
        for x in 65..128 {
            set_region(&mut chunks, chunks_x, x, y, 2);
        }
    }
    let err = validate_map(&chunks, &[], &[], 128, 64).expect_err("split map must fail");
    assert!(
        matches!(err, ValidationError::NotConnected { isolated_count: 1 }),
        "got {err:?}"
    );
}

/// Two overlapping footprints must produce EntityOverlap.
#[test]
fn validate_entity_overlap() {
    let chunks = plain_map(1, 1);
    let entities = vec![
        entity(
            1,
            EntityKind::Bandit,
            10,
            10,
            vec![(0, 0), (1, 0), (0, 1), (1, 1)],
        ),
        entity(
            2,
            EntityKind::Bandit,
            11,
            10,
            vec![(0, 0), (1, 0), (0, 1), (1, 1)],
        ),
    ];
    let err = validate_map(&chunks, &entities, &[], 64, 64).expect_err("overlap must fail");
    assert!(
        matches!(
            err,
            ValidationError::EntityOverlap {
                entity_id: 2,
                other_id: 1
            }
        ),
        "got {err:?}"
    );
}

/// A fully zeroed map must validate without panicking.
#[test]
fn validate_empty_map() {
    let chunks = plain_map(1, 1);
    let report = validate_map(&chunks, &[], &[], 64, 64).expect("empty map passes");
    assert!(report.passed);
    assert_eq!(report.stats.total_tiles, 4096);
}

/// A region split into two blocks must produce RegionNotConnected.
#[test]
fn validate_region_disconnected() {
    let chunks_x = 1usize;
    let mut chunks = plain_map(1, 1);
    for y in 0..4 {
        for x in 0..4 {
            set_region(&mut chunks, chunks_x, x, y, 1);
            set_region(&mut chunks, chunks_x, x + 10, y + 10, 1);
        }
    }
    let err = validate_map(&chunks, &[], &[], 64, 64).expect_err("split region must fail");
    assert!(
        matches!(
            err,
            ValidationError::RegionNotConnected {
                region_id: 1,
                tile_count: 32
            }
        ),
        "got {err:?}"
    );
}

/// All five ValidationError variants keep their exact Display strings.
#[test]
fn validation_error_variants() {
    assert_eq!(
        ValidationError::NotConnected { isolated_count: 2 }.to_string(),
        "map is not fully connected: 2 isolated passable regions"
    );
    assert_eq!(
        ValidationError::RegionBoundaryOpen { region_id: 3 }.to_string(),
        "region 3 boundary is not closed"
    );
    assert_eq!(
        ValidationError::EntityOverlap {
            entity_id: 1,
            other_id: 2
        }
        .to_string(),
        "entity 1 footprint overlaps with entity 2"
    );
    assert_eq!(
        ValidationError::EntityOnImpassable {
            entity_id: 7,
            x: 3,
            y: 4
        }
        .to_string(),
        "entity 7 placed on impassable terrain at (3, 4)"
    );
    assert_eq!(
        ValidationError::RegionNotConnected {
            region_id: 5,
            tile_count: 10
        }
        .to_string(),
        "region 5 is not connected (10 tiles)"
    );
}
