//! Map validation pipeline (M3-T3, M12 扩展)。
//!
//! 原有四项检查:
//! 1. connectivity: all region tiles in one passable component;
//! 2. regions: per-region connectivity, boundary and adjacency;
//! 3. resources: resource density and high-level coverage;
//! 4. entities: footprint overlap, bounds and terrain passability.
//!
//! M12 新增:
//! 5. reachability: 城池间路径可达性检查;
//! 6. faction balance: 势力距离和资源平衡分析;
//! 7. expansion sim: 扩张热点模拟.
//!
//! Hard failures surface as [ValidationError] values; the full findings
//! (including warnings) live in [ValidationReport].

mod connectivity;
mod entity_check;
pub mod expansion_sim;
mod faction_balance;
mod reachability;
mod region_check;
mod report;
mod resource_check;

pub use self::report::{
    CityReachabilityReport, ExpansionPreviewReport, FactionBalanceReport, MapStats,
    ValidationIssue, ValidationReport, SEVERITY_ERROR, SEVERITY_WARNING,
};
pub use connectivity::{compute_stats, is_passable};
pub use expansion_sim::{
    generate_expansion_heatmap, generate_round_heatmap, simulate_expansion, ExpansionConflict,
    ExpansionResult,
};
pub use faction_balance::{
    analyze_faction_resources, compute_faction_distances, generate_balance_issues,
    FactionDistanceMatrix, FactionResourceReport, FactionResourceStats,
};
pub use reachability::{
    build_city_connectivity_graph, check_city_reachability, CityConnectivityGraph,
};

use crate::chunk::{Chunk, TILES_PER_CHUNK};
use crate::entity::{Entity, Region};
use crate::faction::Faction;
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
/// Returns Err for structural failures (connectivity, region integrity,
/// entity placement). Resource issues only surface through
/// [ValidationReport::errors] with passed == false.
pub fn validate_map(
    chunks: &[Box<Chunk>],
    entities: &[Entity],
    _regions: &[Region],
    width: u16,
    height: u16,
) -> Result<ValidationReport, ValidationError> {
    validate_map_with_factions(chunks, entities, _regions, &[], width, height, None)
}

/// Validates a full map with optional faction data (M12 扩展)。
///
/// 当 factions 非空时,额外运行势力平衡分析和扩张模拟。
/// export_dir 为 Some 时,生成热力图文件。
pub fn validate_map_with_factions(
    chunks: &[Box<Chunk>],
    entities: &[Entity],
    _regions: &[Region],
    factions: &[Faction],
    width: u16,
    height: u16,
    export_dir: Option<&std::path::Path>,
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

    // M12: 城池间可达性检查
    check_city_reachability(chunks, entities, width, height, &mut report);

    // M12: 填充城池可达性报告
    let city_graph = build_city_connectivity_graph(chunks, entities, width, height);
    let city_count = city_graph.cities.len();
    if city_count >= 2 {
        let total_pairs = city_count * (city_count - 1) / 2;
        // 计算不可达对数(通过检查 report 中的 city_reachability error)
        let unreachable_count = report
            .errors
            .iter()
            .filter(|i| i.category == "city_reachability")
            .count();
        report.city_reachability = Some(CityReachabilityReport {
            total_cities: city_count,
            reachable_pairs: total_pairs - unreachable_count,
            unreachable_pairs: Vec::new(), // 简化:不填充具体索引
        });
    }

    // M12: 势力平衡分析(仅当提供势力数据时)
    if !factions.is_empty() {
        let distance_matrix = compute_faction_distances(factions);
        let resource_report =
            analyze_faction_resources(chunks, factions, entities, width, height, 50);

        let balance_issues = generate_balance_issues(factions, &distance_matrix, &resource_report);
        report.warnings.extend(balance_issues);

        let overall_score = (distance_matrix.balance_score + resource_report.balance_score) / 2.0;
        report.faction_balance = Some(FactionBalanceReport {
            faction_ids: distance_matrix.faction_ids.clone(),
            distance_matrix: distance_matrix.distances.clone(),
            avg_distance: distance_matrix.avg_distance,
            min_distance: distance_matrix.min_distance,
            max_distance: distance_matrix.max_distance,
            distance_balance_score: distance_matrix.balance_score,
            resource_balance_score: resource_report.balance_score,
            overall_score,
        });

        // M12: 扩张模拟
        let expansion = simulate_expansion(chunks, factions, width, height, 50);

        // 生成热力图文件(如果有导出目录)
        let heatmap_path = if let Some(dir) = export_dir {
            let heatmap_png = generate_expansion_heatmap(&expansion, factions);
            let path = dir.join("expansion_heatmap.png");
            if let Err(e) = std::fs::write(&path, &heatmap_png) {
                report.warnings.push(ValidationIssue {
                    category: "export".to_string(),
                    severity: SEVERITY_WARNING.to_string(),
                    message: format!("failed to write heatmap: {e}"),
                    tiles: Vec::new(),
                });
            }
            path.to_string_lossy().to_string()
        } else {
            String::new()
        };

        report.expansion_preview = Some(ExpansionPreviewReport {
            faction_tiles: expansion.faction_tiles.clone(),
            conflict_count: expansion.conflicts.len(),
            heatmap_path,
        });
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
pub(crate) fn grid_field<T: Copy + Default>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{Chunk, ChunkCoord};
    use crate::entity::{Entity, EntityKind};
    use crate::faction::{AiBlueprint, Faction, FactionResources};

    fn make_chunk(cx: u16, cy: u16) -> Box<Chunk> {
        Chunk::new(ChunkCoord { cx, cy })
    }

    fn make_city(id: u32, x: u16, y: u16) -> Entity {
        Entity {
            id,
            kind: EntityKind::MainCity,
            x,
            y,
            footprint: vec![(0, 0)],
            owner: 0,
            props: Default::default(),
        }
    }

    fn make_faction(id: u16, name: &str, start_pos: (u16, u16)) -> Faction {
        Faction {
            id,
            name: name.to_owned(),
            color: [0, 0, 0],
            start_pos,
            start_resources: FactionResources::default(),
            ai_blueprint: AiBlueprint::None,
            diplomacy: vec![],
            props: Default::default(),
        }
    }

    #[test]
    fn validate_with_factions() {
        let chunks = vec![
            make_chunk(0, 0),
            make_chunk(1, 0),
            make_chunk(0, 1),
            make_chunk(1, 1),
        ];

        let entities = vec![make_city(1, 10, 10), make_city(2, 100, 100)];

        let factions = vec![
            make_faction(1, "A", (10, 10)),
            make_faction(2, "B", (100, 100)),
        ];

        let report = validate_map_with_factions(&chunks, &entities, &[], &factions, 128, 128, None)
            .expect("validation should pass");

        assert!(
            report.passed,
            "expected passed, got errors: {:?}",
            report.errors
        );
        assert!(report.city_reachability.is_some());
        assert!(report.faction_balance.is_some());
        assert!(report.expansion_preview.is_some());

        let balance = report.faction_balance.as_ref().unwrap();
        assert_eq!(balance.faction_ids.len(), 2);
        assert!(balance.overall_score >= 0.0 && balance.overall_score <= 1.0);

        let expansion = report.expansion_preview.as_ref().unwrap();
        assert!(!expansion.faction_tiles.is_empty());
    }
}
