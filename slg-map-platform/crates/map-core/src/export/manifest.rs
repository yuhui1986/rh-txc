//! Manifest generation for the runtime export (design doc 6.2).

use serde::{Deserialize, Serialize};

use crate::chunk::ChunkCoord;
use crate::gen::GenConfig;
use crate::io::chunk_file_name;
use crate::CHUNK_SIZE;

/// One chunk entry inside manifest.json.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestChunk {
    pub cx: u16,
    pub cy: u16,
    /// File name relative to the chunks/ directory.
    pub file: String,
}

/// Root structure of manifest.json (design doc 6.2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u32,
    pub width: u16,
    pub height: u16,
    pub chunk_size: u16,
    pub chunks_x: u16,
    pub chunks_y: u16,
    pub chunks: Vec<ManifestChunk>,
    pub generated_at: String,
    pub generator_seed: u64,
}

/// Builds the runtime manifest for a map described by config.
///
/// The export re-encodes the full chunk grid, so every grid slot appears
/// in the chunk index, enumerated row by row (cy outer, cx inner).
pub fn build_manifest(config: &GenConfig) -> Manifest {
    let chunks_x = config.width / CHUNK_SIZE;
    let chunks_y = config.height / CHUNK_SIZE;
    let mut chunks = Vec::with_capacity(usize::from(chunks_x) * usize::from(chunks_y));
    for cy in 0..chunks_y {
        for cx in 0..chunks_x {
            chunks.push(ManifestChunk {
                cx,
                cy,
                file: chunk_file_name(ChunkCoord { cx, cy }),
            });
        }
    }
    Manifest {
        format_version: 1,
        width: config.width,
        height: config.height,
        chunk_size: CHUNK_SIZE,
        chunks_x,
        chunks_y,
        chunks,
        generated_at: utc_now_string(),
        generator_seed: config.seed,
    }
}

/// Formats a unix timestamp as "YYYY-MM-DDTHH:MM:SSZ" (UTC) without
/// pulling in a time crate (dependency whitelist, design doc 2.1).
pub fn format_utc(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs_of_day = unix_seconds.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days as i32);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60
    )
}

/// Current wall-clock time formatted as "YYYY-MM-DDTHH:MM:SSZ" (UTC).
pub fn utc_now_string() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format_utc(seconds)
}

/// Converts days since 1970-01-01 to a civil (year, month, day) date.
///
/// Howard Hinnant's civil_from_days algorithm, valid for the date range
/// relevant to map generation timestamps.
fn civil_from_days(z: i32) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i32 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_utc_handles_epoch() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn format_utc_handles_known_date() {
        // 2026-08-07T00:00:00Z is day 20672 since the unix epoch.
        assert_eq!(format_utc(20_672 * 86_400), "2026-08-07T00:00:00Z");
        assert_eq!(format_utc(20_672 * 86_400 + 3661), "2026-08-07T01:01:01Z");
    }

    #[test]
    fn utc_now_string_has_expected_shape() {
        let now = utc_now_string();
        assert_eq!(now.len(), 20);
        assert!(now.ends_with('Z'));
        assert_eq!(&now[10..11], "T");
    }

    #[test]
    fn build_manifest_lists_every_chunk() {
        let config = GenConfig::default();
        let manifest = build_manifest(&config);
        assert_eq!(manifest.format_version, 1);
        assert_eq!(manifest.width, 2048);
        assert_eq!(manifest.height, 1536);
        assert_eq!(manifest.chunk_size, 64);
        assert_eq!(manifest.chunks_x, 32);
        assert_eq!(manifest.chunks_y, 24);
        assert_eq!(manifest.chunks.len(), 768);
        assert_eq!(manifest.generator_seed, config.seed);
        let first = &manifest.chunks[0];
        assert_eq!((first.cx, first.cy), (0, 0));
        assert_eq!(first.file, "c_0000_0000.bin");
        let last = &manifest.chunks[767];
        assert_eq!((last.cx, last.cy), (31, 23));
        assert_eq!(last.file, "c_0031_0023.bin");
        assert!(manifest.generated_at.ends_with('Z'));
    }
}
