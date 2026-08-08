//! End-to-end export pipeline: load map.pkg -> validate -> write the
//! runtime directory (design doc 6.1 and 6.5).

use std::fs;
use std::path::{Path, PathBuf};

use crate::chunk::Chunk;
use crate::entity::{EntitiesFile, Entity, Region, RegionsFile};
use crate::event::EventsFile;
use crate::faction::{Faction, FactionsFile};
use crate::gen::GenConfig;
use crate::io::{chunk_file_name, parse_chunk_file_name, read_chunk, write_chunk};
use crate::validate::{generate_expansion_heatmap, simulate_expansion, validate_map_with_factions};
use crate::victory::VictoryConfig;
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

    let report = validate_map_with_factions(
        &pkg.chunks,
        &pkg.entities,
        &pkg.regions,
        &pkg.factions,
        pkg.config.width,
        pkg.config.height,
        Some(&output_dir),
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

    // M6: export factions.json
    let factions_path = output_dir.join("factions.json");
    write_json(
        &factions_path,
        &FactionsFile {
            factions: pkg.factions.clone(),
        },
    )?;

    // M8: export victory.json (optional)
    let victory_path = output_dir.join("victory.json");
    if let Some(ref vc) = pkg.victory {
        write_json(&victory_path, vc)?;
    }

    // M8: export events.json
    let events_path = output_dir.join("events.json");
    write_json(&events_path, &pkg.events)?;

    let minimap_bytes = generate_minimap(&pkg.chunks, pkg.config.width, pkg.config.height)?;
    let minimap_path = output_dir.join("minimap.png");
    fs::write(&minimap_path, &minimap_bytes)?;

    // M12: expansion heatmap
    let expansion_heatmap_path = if !pkg.factions.is_empty() {
        let expansion = simulate_expansion(
            &pkg.chunks,
            &pkg.factions,
            pkg.config.width,
            pkg.config.height,
            50,
        );
        let heatmap_bytes = generate_expansion_heatmap(&expansion, &pkg.factions);
        let path = output_dir.join("expansion_heatmap.png");
        fs::write(&path, &heatmap_bytes)?;
        path.display().to_string()
    } else {
        String::new()
    };

    Ok(ExportResult {
        chunk_count: pkg.chunks.len(),
        manifest_path: manifest_path.display().to_string(),
        entities_path: entities_path.display().to_string(),
        regions_path: regions_path.display().to_string(),
        factions_path: factions_path.display().to_string(),
        victory_path: victory_path.display().to_string(),
        events_path: events_path.display().to_string(),
        minimap_path: minimap_path.display().to_string(),
        expansion_heatmap_path,
        warnings,
    })
}

/// A map.pkg directory loaded into memory.
struct LoadedPkg {
    config: GenConfig,
    chunks: Vec<Box<Chunk>>,
    entities: Vec<Entity>,
    regions: Vec<Region>,
    factions: Vec<Faction>,
    victory: Option<VictoryConfig>,
    events: EventsFile,
}

/// Reads a map.pkg directory: config.json + chunks/*.bin + optional
/// entities.json / regions.json / factions.json (missing JSON files yield empty lists).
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
    let factions = read_factions(&path.join("factions.json"))?;
    let victory = read_victory(&path.join("victory.json"))?;
    let events = read_events(&path.join("events.json"))?;
    Ok(LoadedPkg {
        config,
        chunks,
        entities,
        regions,
        factions,
        victory,
        events,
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

fn read_victory(path: &Path) -> Result<Option<VictoryConfig>, ExportError> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    let config: VictoryConfig = serde_json::from_str(&text)
        .map_err(|err| ExportError::SerializeError(format!("parse victory.json: {err}")))?;
    Ok(Some(config))
}

fn read_events(path: &Path) -> Result<EventsFile, ExportError> {
    if !path.exists() {
        return Ok(EventsFile { events: Vec::new() });
    }
    let text = fs::read_to_string(path)?;
    let file: EventsFile = serde_json::from_str(&text)
        .map_err(|err| ExportError::SerializeError(format!("parse events.json: {err}")))?;
    Ok(file)
}

fn read_factions(path: &Path) -> Result<Vec<Faction>, ExportError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    let file: FactionsFile = serde_json::from_str(&text)
        .map_err(|err| ExportError::SerializeError(format!("parse factions.json: {err}")))?;
    Ok(file.factions)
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

    /// M6: export pipeline generates factions.json.
    #[test]
    fn export_creates_factions_json() {
        use crate::faction::{AiBlueprint, DiplomacyEntry, DiplomacyStatus, FactionResources};
        use std::collections::BTreeMap;

        let tmp = tempfile::tempdir().expect("tempdir");
        let input = tmp.path().join("input");
        let output = tmp.path().join("output");

        // Build minimal map.pkg
        std::fs::create_dir_all(input.join("chunks")).expect("mkdir");
        let chunk = crate::Chunk::new(crate::ChunkCoord { cx: 0, cy: 0 });
        std::fs::write(
            input.join("chunks").join("c_0000_0000.bin"),
            crate::codec::encode(&chunk).expect("encode"),
        )
        .expect("write chunk");
        let config = crate::gen::GenConfig {
            width: 64,
            height: 64,
            seed: 1,
            ..Default::default()
        };
        std::fs::write(
            input.join("config.json"),
            serde_json::to_vec(&config).expect("serialize config"),
        )
        .expect("write config");
        std::fs::write(
            input.join("entities.json"),
            serde_json::to_vec(&EntitiesFile { entities: vec![] }).expect("serialize"),
        )
        .expect("write entities");

        // Write factions.json in input
        let factions = FactionsFile {
            factions: vec![Faction {
                id: 1,
                name: "魏".to_owned(),
                color: [52, 73, 134],
                start_pos: (10, 20),
                start_resources: FactionResources::default(),
                ai_blueprint: AiBlueprint::None,
                diplomacy: vec![DiplomacyEntry {
                    target_faction_id: 2,
                    status: DiplomacyStatus::Hostile,
                }],
                props: BTreeMap::new(),
            }],
        };
        std::fs::write(
            input.join("factions.json"),
            serde_json::to_vec_pretty(&factions).expect("serialize factions"),
        )
        .expect("write factions");

        let config = ExportConfig {
            input_dir: input.display().to_string(),
            output_dir: output.display().to_string(),
            overwrite: true,
        };
        let result = export_map(&config).expect("export");

        // Verify factions.json exists in output
        assert!(std::path::Path::new(&result.factions_path).exists());
        let raw = std::fs::read(&result.factions_path).expect("read factions.json");
        let restored: FactionsFile = serde_json::from_slice(&raw).expect("parse factions.json");
        assert_eq!(restored.factions.len(), 1);
        assert_eq!(restored.factions[0].id, 1);
        assert_eq!(restored.factions[0].name, "魏");
        assert_eq!(restored.factions[0].color, [52, 73, 134]);
    }

    #[test]
    fn export_creates_victory_json() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let input = tmp.path().join("input");
        let output = tmp.path().join("output");

        std::fs::create_dir_all(input.join("chunks")).expect("mkdir");
        let chunk = crate::Chunk::new(crate::ChunkCoord { cx: 0, cy: 0 });
        std::fs::write(
            input.join("chunks").join("c_0000_0000.bin"),
            crate::codec::encode(&chunk).expect("encode"),
        )
        .expect("write chunk");
        let config = crate::gen::GenConfig {
            width: 64,
            height: 64,
            seed: 1,
            ..Default::default()
        };
        std::fs::write(
            input.join("config.json"),
            serde_json::to_vec(&config).expect("serialize config"),
        )
        .expect("write config");
        std::fs::write(
            input.join("entities.json"),
            serde_json::to_vec(&EntitiesFile { entities: vec![] }).expect("serialize"),
        )
        .expect("write entities");

        // Write victory.json in input
        let victory = crate::VictoryConfig {
            conditions: vec![crate::VictoryCondition::OccupyLuoyang],
            mode: crate::VictoryMode::Any,
        };
        std::fs::write(
            input.join("victory.json"),
            serde_json::to_vec_pretty(&victory).expect("serialize victory"),
        )
        .expect("write victory");

        let config = ExportConfig {
            input_dir: input.display().to_string(),
            output_dir: output.display().to_string(),
            overwrite: true,
        };
        let result = export_map(&config).expect("export");
        assert!(std::path::Path::new(&result.victory_path).exists());
        let raw = std::fs::read(&result.victory_path).expect("read victory.json");
        let restored: crate::VictoryConfig =
            serde_json::from_slice(&raw).expect("parse victory.json");
        assert_eq!(restored.conditions.len(), 1);
        assert_eq!(
            restored.conditions[0],
            crate::VictoryCondition::OccupyLuoyang
        );
        assert_eq!(restored.mode, crate::VictoryMode::Any);
    }

    #[test]
    fn export_creates_events_json() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let input = tmp.path().join("input");
        let output = tmp.path().join("output");

        std::fs::create_dir_all(input.join("chunks")).expect("mkdir");
        let chunk = crate::Chunk::new(crate::ChunkCoord { cx: 0, cy: 0 });
        std::fs::write(
            input.join("chunks").join("c_0000_0000.bin"),
            crate::codec::encode(&chunk).expect("encode"),
        )
        .expect("write chunk");
        let config = crate::gen::GenConfig {
            width: 64,
            height: 64,
            seed: 1,
            ..Default::default()
        };
        std::fs::write(
            input.join("config.json"),
            serde_json::to_vec(&config).expect("serialize config"),
        )
        .expect("write config");
        std::fs::write(
            input.join("entities.json"),
            serde_json::to_vec(&EntitiesFile { entities: vec![] }).expect("serialize"),
        )
        .expect("write entities");

        // Write events.json in input
        let events = crate::EventsFile {
            events: vec![crate::GameEvent {
                id: 1,
                name: "test_event".to_owned(),
                trigger: crate::EventTrigger::OnTick { tick: 100 },
                actions: vec![crate::EventAction::ShowMessage {
                    text: "hello".to_owned(),
                }],
                once: true,
                enabled: true,
            }],
        };
        std::fs::write(
            input.join("events.json"),
            serde_json::to_vec_pretty(&events).expect("serialize events"),
        )
        .expect("write events");

        let config = ExportConfig {
            input_dir: input.display().to_string(),
            output_dir: output.display().to_string(),
            overwrite: true,
        };
        let result = export_map(&config).expect("export");
        assert!(std::path::Path::new(&result.events_path).exists());
        let raw = std::fs::read(&result.events_path).expect("read events.json");
        let restored: crate::EventsFile = serde_json::from_slice(&raw).expect("parse events.json");
        assert_eq!(restored.events.len(), 1);
        assert_eq!(restored.events[0].id, 1);
        assert_eq!(restored.events[0].name, "test_event");
        assert!(restored.events[0].once);
    }
}
