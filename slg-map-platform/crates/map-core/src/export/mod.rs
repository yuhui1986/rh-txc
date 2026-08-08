//! T4: runtime export module - takes a generated map.pkg directory and
//! publishes it into the runtime directory consumed by the SLG server.
//!
//! Pipeline (design doc 6.1): load package -> validate -> re-encode
//! chunks -> write manifest.json / entities.json / regions.json /
//! factions.json / minimap.png.

pub mod manifest;
mod minimap;
mod pipeline;

pub use self::minimap::{generate_minimap, MINIMAP_HEIGHT, MINIMAP_WIDTH};
pub use self::pipeline::export_map;

/// Export run configuration (design doc 6.5).
#[derive(Debug, Clone)]
pub struct ExportConfig {
    /// map.pkg directory path.
    pub input_dir: String,
    /// runtime/ output directory path.
    pub output_dir: String,
    /// Replace an existing output directory instead of failing.
    pub overwrite: bool,
}

/// Summary of a successful export run (design doc 6.5).
#[derive(Debug, Clone)]
pub struct ExportResult {
    pub chunk_count: usize,
    pub manifest_path: String,
    pub entities_path: String,
    pub regions_path: String,
    pub factions_path: String,
    pub victory_path: String,
    pub events_path: String,
    pub minimap_path: String,
    /// M12: expansion heatmap file path.
    pub expansion_heatmap_path: String,
    /// Human-readable validation warnings carried through from the pipeline.
    pub warnings: Vec<String>,
}

/// Export failures (design doc 6.7).
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    SerializeError(String),

    #[error("validation failed before export: {0}")]
    ValidateFailed(String),

    #[error("chunk file missing: {0}")]
    ChunkMissing(String),

    #[error("manifest field mismatch: {0}")]
    ManifestMismatch(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_covers_every_variant() {
        let cases = [
            ExportError::Io(std::io::Error::other("read failure")),
            ExportError::SerializeError("config.json is not valid JSON".to_owned()),
            ExportError::ValidateFailed("region 3 is unreachable".to_owned()),
            ExportError::ChunkMissing("c_0001_0000.bin".to_owned()),
            ExportError::ManifestMismatch("chunk coord disagrees with file name".to_owned()),
        ];
        let rendered: Vec<String> = cases.iter().map(ToString::to_string).collect();
        assert_eq!(rendered.len(), 5);
        assert!(rendered[0].contains("io error"));
        assert!(rendered[0].contains("read failure"));
        assert!(rendered[1].contains("serialization error"));
        assert!(rendered[2].contains("validation failed"));
        assert!(rendered[2].contains("region 3 is unreachable"));
        assert!(rendered[3].contains("chunk file missing"));
        assert!(rendered[3].contains("c_0001_0000.bin"));
        assert!(rendered[4].contains("manifest field mismatch"));
    }
}
