//! Validation report types shared by all checker passes (M3-T3, M12 扩展).

use serde::Serialize;

/// Severity marker for failing issues.
pub const SEVERITY_ERROR: &str = "error";
/// Severity marker for advisory issues that do not fail validation.
pub const SEVERITY_WARNING: &str = "warning";

/// A single validation finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationIssue {
    /// Issue category.
    pub category: String,
    /// error or warning.
    pub severity: String,
    /// Human-readable description.
    pub message: String,
    /// Sample of related tile coordinates (may be empty).
    pub tiles: Vec<(u16, u16)>,
}

/// Aggregated map statistics computed during validation.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MapStats {
    pub total_tiles: u64,
    /// (terrain name, tile count) for every terrain value.
    pub terrain_counts: Vec<(String, u64)>,
    pub region_count: u16,
    pub entity_count: usize,
    /// passable tiles / total tiles in [0.0, 1.0]; 0.0 for empty maps.
    pub passable_ratio: f64,
}

/// M12: city reachability report.
#[derive(Debug, Clone, Serialize)]
pub struct CityReachabilityReport {
    pub total_cities: usize,
    pub reachable_pairs: usize,
    pub unreachable_pairs: Vec<(usize, usize)>,
}

/// M12: faction balance report.
#[derive(Debug, Clone, Serialize)]
pub struct FactionBalanceReport {
    pub faction_ids: Vec<u16>,
    pub distance_matrix: Vec<Vec<u32>>,
    pub avg_distance: f64,
    pub min_distance: u32,
    pub max_distance: u32,
    pub distance_balance_score: f64,
    pub resource_balance_score: f64,
    pub overall_score: f64,
}

/// M12: expansion preview report.
#[derive(Debug, Clone, Serialize)]
pub struct ExpansionPreviewReport {
    pub faction_tiles: Vec<(u16, u32)>,
    pub conflict_count: usize,
    pub heatmap_path: String,
}

/// Full validation outcome: pass flag, issues and statistics.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ValidationReport {
    ///     rue when no error-severity issue was recorded.
    pub passed: bool,
    pub errors: Vec<ValidationIssue>,
    pub warnings: Vec<ValidationIssue>,
    pub stats: MapStats,
    /// M12: city reachability report.
    pub city_reachability: Option<CityReachabilityReport>,
    /// M12: faction balance report.
    pub faction_balance: Option<FactionBalanceReport>,
    /// M12: expansion preview report.
    pub expansion_preview: Option<ExpansionPreviewReport>,
}

impl ValidationReport {
    /// Creates an empty report.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an error-severity issue.
    pub fn error(
        &mut self,
        category: impl Into<String>,
        message: impl Into<String>,
        tiles: Vec<(u16, u16)>,
    ) {
        self.errors.push(ValidationIssue {
            category: category.into(),
            severity: SEVERITY_ERROR.to_string(),
            message: message.into(),
            tiles,
        });
    }

    /// Records a warning-severity issue.
    pub fn warning(
        &mut self,
        category: impl Into<String>,
        message: impl Into<String>,
        tiles: Vec<(u16, u16)>,
    ) {
        self.warnings.push(ValidationIssue {
            category: category.into(),
            severity: SEVERITY_WARNING.to_string(),
            message: message.into(),
            tiles,
        });
    }
}
