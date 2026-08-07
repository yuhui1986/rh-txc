//! End-to-end export pipeline: load map.pkg -> validate -> write the
//! runtime directory (design doc 6.1 and 6.5).

use std::fs;
use std::path::{Path, PathBuf};

use crate::chunk::Chunk;
use crate::entity::{EntitiesFile, Entity, Region, RegionsFile};
use crate::gen::GenConfig;
use crate::io::{chunk_file_name, parse_chunk_file_name, read_chunk, write_chunk};
use crate::validate::validate_map;
use crate::CHUNK_SIZE;

use super::manifest::build_manifest;
use super::minimap::generate_minimap;
use super::{ExportConfig, ExportError, ExportResult};

/// Executes the export pipeline.
///
/// The pipeline aborts on any hard validation error; warnings are carried
/// into ExportResult for reporting.
pub fn export_map(config: &ExportConfig) -> Result<ExportResult, ExportError> {
    let input_dir = PathBuf::from(&config.input_dir);
    let output_dir = PathBuf::from(&config.output_dir);
    if same_dir(&input_dir, &output_dir) {
        return Err(ExportError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "input package and output directory must be different",
        )));
    }

    let pkg = load_pkg(&input_dir)?;

    let report = validate_map(
        &pkg.chunks,
        &pkg.entities,
        &pkg.regions,
        pkg.config.width,
        pkg.config.height,
    )
    .map_err(|err| ExportError::ValidateFailed(err.to_string()))?;
    if !report.passed {
        let reasons: Vec<&str> = report
            .errors
            .iter()
            .map(|issue| issue.message.as_str())
            .collect();
        return Err(ExportError::ValidateFailed(reasons.join("; ")));
    }
    let warnings = report
        .warnings
        .iter()
        .map(|issue| format!("[{}] {}", issue.category, issue.message))
        .collect();

    prepare_output_dir(&output_dir, config.overwrite)?;

    let chunks_dir = output_dir.join("chunks");
    fs::create_dir_all(&chunks_dir)?;
    for chunk in &pkg.chunks {
        let path = chunks_dir.join(chunk_file_name(chunk.coord));
        write_chunk(&path, chunk).map_err(|err| {
            ExportError::SerializeError(format!("encode {}: {err}", path.display()))
        })?;
    }

    let manifest = build_manifest(&pkg.config);
    let manifest_path = output_dir.join("manifest.json");
    write_json(&manifest_path, &manifest)?;

    let entities_path = output_dir.join("entities.json");
    write_json(
        &entities_path,
        &EntitiesFile {
            entities: pkg.entities.clone(),
        },
    )?;

    let regions_path = output_dir.join("regions.json");
    write_json(
        &regions_path,
        &RegionsFile {
            regions: pkg.regions.clone(),
        },
    )?;

    let minimap_bytes = generate_minimap(&pkg.chunks, pkg.config.width, pkg.config.height)?;
    let minimap_path = output_dir.join("minimap.png");
    fs::write(&minimap_path, &minimap_bytes)?;

    Ok(ExportResult {
        chunk_count: pkg.chunks.len(),
        manifest_path: manifest_path.display().to_string(),
        entities_path: entities_path.display().to_string(),
        regions_path: regions_path.display().to_string(),
        minimap_path: minimap_path.display().to_string(),
        warnings,
    })
}

/// A map.pkg directory loaded into memory.
struct LoadedPkg {
    config: GenConfig,
    chunks: Vec<Box<Chunk>>,
    entities: Vec<Entity>,
    regions: Vec<Region>,
}

/// Reads a map.pkg directory: config.json + chunks/*.bin + optional
/// entities.json / regions.json (missing JSON files yield empty lists).
fn load_pkg(path: &Path) -> Result<LoadedPkg, ExportError> {
    let config_text = fs::read_to_string(path.join("config.json"))?;
    let config: GenConfig = serde_json::from_str(&config_text)
        .map_err(|err| ExportError::SerializeError(format!("parse config.json: {err}")))?;

    let chunks_dir = path.join("chunks");
    let mut names = Vec::new();
    for entry in fs::read_dir(&chunks_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".bin") {
            names.push(name);
        }
    }
    let chunks_x = usize::from(config.width / CHUNK_SIZE);
    let chunks_y = usize::from(config.height / CHUNK_SIZE);
    let expected = chunks_x * chunks_y;
    if names.len() != expected {
        return Err(ExportError::ChunkMissing(format!(
            "found {} chunk files under {}, expected {expected}",
            names.len(),
            chunks_dir.display()
        )));
    }

    let mut slots: Vec<Option<Box<Chunk>>> = vec![None; expected];
    for name in &names {
        let coord = parse_chunk_file_name(name).map_err(|err| {
            ExportError::SerializeError(format!("parse chunk file name {name}: {err}"))
        })?;
        let idx = usize::from(coord.cy) * chunks_x + usize::from(coord.cx);
        if idx >= expected {
            return Err(ExportError::ManifestMismatch(format!(
                "chunk {name} lies outside the configured map bounds"
            )));
        }
        if slots[idx].is_some() {
            return Err(ExportError::ManifestMismatch(format!(
                "duplicate chunk file {name}"
            )));
        }
        let chunk = read_chunk(&chunks_dir.join(name))
            .map_err(|err| ExportError::SerializeError(format!("decode {name}: {err}")))?;
        if chunk.coord.cx != coord.cx || chunk.coord.cy != coord.cy {
            return Err(ExportError::ManifestMismatch(format!(
                "chunk {name} stores coord ({}, {}) in its header",
                chunk.coord.cx, chunk.coord.cy
            )));
        }
        slots[idx] = Some(chunk);
    }
    let chunks = slots.into_iter().flatten().collect::<Vec<_>>();
    if chunks.len() != expected {
        return Err(ExportError::ChunkMissing(
            "chunk grid is incomplete after loading".to_owned(),
        ));
    }

    let entities = read_entities(&path.join("entities.json"))?;
    let regions = read_regions(&path.join("regions.json"))?;
    Ok(LoadedPkg {
        config,
        chunks,
        entities,
        regions,
    })
}

fn read_entities(path: &Path) -> Result<Vec<Entity>, ExportError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    let file: EntitiesFile = serde_json::from_str(&text)
        .map_err(|err| ExportError::SerializeError(format!("parse entities.json: {err}")))?;
    Ok(file.entities)
}

fn read_regions(path: &Path) -> Result<Vec<Region>, ExportError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    let file: RegionsFile = serde_json::from_str(&text)
        .map_err(|err| ExportError::SerializeError(format!("parse regions.json: {err}")))?;
    Ok(file.regions)
}

fn prepare_output_dir(dir: &Path, overwrite: bool) -> Result<(), ExportError> {
    if dir.exists() {
        if !overwrite {
            return Err(ExportError::Io(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "output directory {} already exists (use --overwrite)",
                    dir.display()
                ),
            )));
        }
        fs::remove_dir_all(dir)?;
    }
    fs::create_dir_all(dir)?;
    Ok(())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let resolved_a = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let resolved_b = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    resolved_a == resolved_b
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), ExportError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        ExportError::SerializeError(format!("serialize {}: {err}", path.display()))
    })?;
    fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_dir_detects_identical_paths() {
        let dir = std::env::temp_dir();
        assert!(same_dir(&dir, &dir));
        assert!(!same_dir(
            &dir.join("map-export-a"),
            &dir.join("map-export-b")
        ));
    }
}
