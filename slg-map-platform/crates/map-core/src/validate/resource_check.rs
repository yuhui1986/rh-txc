//! Resource density checks (M3-T3).
//!
//! Generated maps currently leave `chunk.resource`/`chunk.level` zeroed, so
//! these checks act as guards for future data and always pass on the M3
//! pipeline output.

use super::report::ValidationReport;
use super::ValidationError;

/// Level at which a tile must carry a resource deposit.
const MIN_RESOURCE_LEVEL: u8 = 8;

/// Checks resource distribution sanity:
/// - resource tiles must not exceed 30% of the map;
/// - tiles with level >= 8 must carry a resource.
///
/// Findings are recorded as report errors; there is no dedicated
/// [`ValidationError`] variant, so this check always returns `Ok`.
pub fn check_resources(
    resource: &[u8],
    level: &[u8],
    width: u16,
    report: &mut ValidationReport,
) -> Result<(), ValidationError> {
    let total = resource.len();
    if total == 0 {
        return Ok(());
    }
    let w = usize::from(width).max(1);

    let resource_tiles = resource.iter().filter(|&&value| value != 0).count();
    // resource_tiles / total > 0.30 without floating point arithmetic.
    if resource_tiles.saturating_mul(10) > total.saturating_mul(3) {
        report.error(
            "resource",
            format!("{resource_tiles}/{total} tiles carry resources (limit 30%)"),
            Vec::new(),
        );
    }

    let barren: Vec<usize> = level
        .iter()
        .enumerate()
        .filter(|(idx, &lvl)| {
            lvl >= MIN_RESOURCE_LEVEL && resource.get(*idx).copied().unwrap_or(0) == 0
        })
        .map(|(idx, _)| idx)
        .collect();
    if !barren.is_empty() {
        let sample: Vec<(u16, u16)> = barren
            .iter()
            .take(16)
            .map(|&idx| ((idx % w) as u16, (idx / w) as u16))
            .collect();
        report.error(
            "resource",
            format!(
                "{} tiles with level >= {MIN_RESOURCE_LEVEL} carry no resource",
                barren.len()
            ),
            sample,
        );
    }
    Ok(())
}
