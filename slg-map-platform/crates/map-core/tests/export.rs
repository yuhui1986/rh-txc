//! M3-T4 export pipeline tests (design doc 8.3 + ExportError coverage).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use image::GenericImageView;
use map_core::chunk::ChunkCoord;
use map_core::entity::{EntitiesFile, Entity, EntityKind, RegionsFile};
use map_core::export::manifest::Manifest;
use map_core::export::{export_map, ExportConfig, ExportError, MINIMAP_HEIGHT, MINIMAP_WIDTH};
use map_core::gen::{generate_map, GenConfig};
use map_core::{chunk_file_name, read_chunk, write_chunk, Chunk, CHUNK_SIZE};

struct SharedPkg {
    dir: PathBuf,
    width: u16,
    height: u16,
    entity_count: usize,
    region_count: usize,
}

static SHARED: OnceLock<SharedPkg> = OnceLock::new();

/// Generates the default map once and writes a map.pkg layout into a
/// unique temp directory shared by all tests in this binary.
fn shared_pkg() -> &'static SharedPkg {
    SHARED.get_or_init(|| {
        let map = generate_map(&GenConfig::default()).expect("generation succeeds");
        let dir = std::env::temp_dir().join(format!("map-t4-pkg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let chunks_dir = dir.join("chunks");
        std::fs::create_dir_all(&chunks_dir).expect("create pkg chunks dir");
        for chunk in &map.chunks {
            write_chunk(&chunks_dir.join(chunk_file_name(chunk.coord)), chunk)
                .expect("write chunk");
        }
        std::fs::write(
            dir.join("config.json"),
            serde_json::to_string_pretty(&map.config).expect("serialize config"),
        )
        .expect("write config.json");
        std::fs::write(
            dir.join("entities.json"),
            serde_json::to_string_pretty(&EntitiesFile {
                entities: map.entities.clone(),
            })
            .expect("serialize entities"),
        )
        .expect("write entities.json");
        std::fs::write(
            dir.join("regions.json"),
            serde_json::to_string_pretty(&RegionsFile {
                regions: map.regions.clone(),
            })
            .expect("serialize regions"),
        )
        .expect("write regions.json");
        SharedPkg {
            dir,
            width: map.config.width,
            height: map.config.height,
            entity_count: map.entities.len(),
            region_count: map.regions.len(),
        }
    })
}

fn output_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("map-t4-out-{}-{name}", std::process::id()))
}

fn run_export(name: &str) -> PathBuf {
    let pkg = shared_pkg();
    let out = output_dir(name);
    let config = ExportConfig {
        input_dir: pkg.dir.display().to_string(),
        output_dir: out.display().to_string(),
        overwrite: true,
    };
    export_map(&config).expect("export succeeds");
    out
}

fn count_bin_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .expect("read chunks dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".bin"))
        .count()
}

#[test]
fn export_creates_runtime_dir() {
    let out = run_export("dir");
    assert!(out.is_dir());
    assert!(out.join("chunks").is_dir());
    for name in [
        "manifest.json",
        "entities.json",
        "regions.json",
        "minimap.png",
    ] {
        assert!(out.join(name).is_file(), "{name} missing");
    }
}

#[test]
fn export_chunk_count() {
    let pkg = shared_pkg();
    let out = run_export("count");
    let expected = usize::from(pkg.width / CHUNK_SIZE) * usize::from(pkg.height / CHUNK_SIZE);
    assert_eq!(count_bin_files(&out.join("chunks")), expected);
}

#[test]
fn export_manifest_valid() {
    let out = run_export("manifest");
    let text = std::fs::read_to_string(out.join("manifest.json")).expect("read manifest");
    let manifest: Manifest = serde_json::from_str(&text).expect("parse manifest");
    assert_eq!(manifest.format_version, 1);
    assert_eq!(manifest.width, 2048);
    assert_eq!(manifest.height, 1536);
    assert_eq!(manifest.chunk_size, 64);
    assert_eq!(manifest.chunks_x, 32);
    assert_eq!(manifest.chunks_y, 24);
    assert_eq!(manifest.chunks.len(), 768);
    assert_eq!(manifest.chunks[0].cx, 0);
    assert_eq!(manifest.chunks[0].cy, 0);
    assert_eq!(manifest.chunks[0].file, "c_0000_0000.bin");
    assert_eq!(manifest.generator_seed, 0x5EED);
    assert!(manifest.generated_at.ends_with('Z'));
}

#[test]
fn export_entities_valid() {
    let pkg = shared_pkg();
    let out = run_export("entities");
    let text = std::fs::read_to_string(out.join("entities.json")).expect("read entities");
    let file: EntitiesFile = serde_json::from_str(&text).expect("parse entities");
    assert_eq!(file.entities.len(), pkg.entity_count);
    for entity in &file.entities {
        assert!(entity.id > 0);
        assert!(entity.x < pkg.width);
        assert!(entity.y < pkg.height);
        assert!(!entity.footprint.is_empty());
    }
}

#[test]
fn export_regions_valid() {
    let pkg = shared_pkg();
    let out = run_export("regions");
    let text = std::fs::read_to_string(out.join("regions.json")).expect("read regions");
    let file: RegionsFile = serde_json::from_str(&text).expect("parse regions");
    assert_eq!(file.regions.len(), pkg.region_count);
    for region in &file.regions {
        assert!(region.id > 0);
        assert!(!region.name.is_empty());
        assert!(region.center.0 < pkg.width);
        assert!(region.center.1 < pkg.height);
        // neighbors / strategic_points fields deserialize (may be empty).
        let _ = (&region.neighbors, &region.strategic_points);
    }
}

#[test]
fn export_minimap_dimensions() {
    let out = run_export("minimap");
    let bytes = std::fs::read(out.join("minimap.png")).expect("read minimap");
    let img = image::load_from_memory(&bytes).expect("decode png");
    assert_eq!(img.dimensions(), (MINIMAP_WIDTH, MINIMAP_HEIGHT));
}

#[test]
fn export_round_trip() {
    let pkg = shared_pkg();
    let out = run_export("round-trip");
    let chunks_x = usize::from(pkg.width / CHUNK_SIZE);
    let chunks_y = usize::from(pkg.height / CHUNK_SIZE);
    let mut seen = vec![false; chunks_x * chunks_y];
    for entry in std::fs::read_dir(out.join("chunks")).expect("read chunks dir") {
        let path = entry.expect("dir entry").path();
        if !path.to_string_lossy().ends_with(".bin") {
            continue;
        }
        let chunk = read_chunk(&path).expect("decode exported chunk");
        let idx = usize::from(chunk.coord.cy) * chunks_x + usize::from(chunk.coord.cx);
        assert!(!seen[idx], "duplicate chunk {:?}", chunk.coord);
        seen[idx] = true;
    }
    assert!(seen.iter().all(|&s| s), "every grid slot exported");
    // Spot-check byte fidelity against the source package.
    let original =
        read_chunk(&pkg.dir.join("chunks").join("c_0000_0000.bin")).expect("read source chunk");
    let exported =
        read_chunk(&out.join("chunks").join("c_0000_0000.bin")).expect("read exported chunk");
    assert_eq!(original, exported);
}

#[test]
fn export_error_io_for_missing_input() {
    let config = ExportConfig {
        input_dir: std::env::temp_dir()
            .join(format!("map-t4-missing-{}", std::process::id()))
            .display()
            .to_string(),
        output_dir: output_dir("err-io").display().to_string(),
        overwrite: true,
    };
    assert!(matches!(export_map(&config), Err(ExportError::Io(_))));
}

#[test]
fn export_error_serialize_for_bad_config() {
    let dir = std::env::temp_dir().join(format!("map-t4-badcfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("chunks")).expect("create dir");
    std::fs::write(dir.join("config.json"), "not json").expect("write config");
    let config = ExportConfig {
        input_dir: dir.display().to_string(),
        output_dir: output_dir("err-serialize").display().to_string(),
        overwrite: true,
    };
    assert!(matches!(
        export_map(&config),
        Err(ExportError::SerializeError(_))
    ));
}

#[test]
fn export_error_chunk_missing() {
    let dir = std::env::temp_dir().join(format!("map-t4-nochunks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("chunks")).expect("create dir");
    std::fs::write(
        dir.join("config.json"),
        serde_json::to_string(&GenConfig::default()).expect("serialize config"),
    )
    .expect("write config");
    let config = ExportConfig {
        input_dir: dir.display().to_string(),
        output_dir: output_dir("err-missing").display().to_string(),
        overwrite: true,
    };
    assert!(matches!(
        export_map(&config),
        Err(ExportError::ChunkMissing(_))
    ));
}

#[test]
fn export_error_validate_failed() {
    // Tiny 64x64 pkg whose two entities share one tile -> validation fails.
    let dir = std::env::temp_dir().join(format!("map-t4-badent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("chunks")).expect("create dir");
    let config = GenConfig {
        width: 64,
        height: 64,
        ..GenConfig::default()
    };
    std::fs::write(
        dir.join("config.json"),
        serde_json::to_string(&config).expect("serialize config"),
    )
    .expect("write config");
    write_chunk(
        &dir.join("chunks").join("c_0000_0000.bin"),
        &Chunk::new(ChunkCoord { cx: 0, cy: 0 }),
    )
    .expect("write chunk");
    let entities = EntitiesFile {
        entities: vec![
            Entity {
                id: 1,
                kind: EntityKind::Bandit,
                x: 10,
                y: 10,
                footprint: vec![(0, 0)],
                owner: 0,
                props: BTreeMap::new(),
            },
            Entity {
                id: 2,
                kind: EntityKind::Bandit,
                x: 10,
                y: 10,
                footprint: vec![(0, 0)],
                owner: 0,
                props: BTreeMap::new(),
            },
        ],
    };
    std::fs::write(
        dir.join("entities.json"),
        serde_json::to_string(&entities).expect("serialize entities"),
    )
    .expect("write entities");
    std::fs::write(
        dir.join("regions.json"),
        serde_json::to_string(&RegionsFile {
            regions: Vec::new(),
        })
        .expect("serialize regions"),
    )
    .expect("write regions");
    let export_config = ExportConfig {
        input_dir: dir.display().to_string(),
        output_dir: output_dir("err-validate").display().to_string(),
        overwrite: true,
    };
    assert!(matches!(
        export_map(&export_config),
        Err(ExportError::ValidateFailed(_))
    ));
}
