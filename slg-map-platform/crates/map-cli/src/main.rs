//! map-cli: 命令行工具(M0 chunk info/verify;M3 §7 generate/validate/export)。
//!
//! 行为规格:
//! - M0 §9-T4:`chunk info <path>` 完整解码后输出摘要,成功 exit 0,错误 stderr + exit 2;
//!   `chunk verify <path>...` 逐个完整解码,输出 OK/FAIL,全过 exit 0,任一失败 exit 1。
//! - M3 §7.1:`generate [OPTIONS]` 程序化生成完整地图,写入 map.pkg 目录
//!   (chunks/*.bin + config.json + entities.json + regions.json),失败 exit 1。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use map_core::entity::{EntitiesFile, Entity, Region, RegionsFile};
use map_core::format::{OFF_CRC32, OFF_VERSION};
use map_core::gen::{generate_map, GenConfig};
use map_core::validate::{validate_map, ValidationReport};

#[derive(Parser)]
#[command(name = "map-cli", version, about = "大地图平台命令行工具")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// chunk 文件相关子命令
    Chunk {
        #[command(subcommand)]
        action: ChunkAction,
    },
    /// 程序化生成完整地图并写入 map.pkg 目录(M3 §7.1)
    Generate {
        /// 随机种子
        #[arg(long, default_value_t = 0x5EED)]
        seed: u64,
        /// 地图宽(tile 数,须 64 倍数)
        #[arg(long, default_value_t = 2048)]
        width: u16,
        /// 地图高(tile 数,须 64 倍数)
        #[arg(long, default_value_t = 1536)]
        height: u16,
        /// 海平面阈值
        #[arg(long = "sea-level", default_value_t = 0.35)]
        sea_level: f64,
        /// 山脉阈值
        #[arg(long = "mountain", default_value_t = 0.70)]
        mountain: f64,
        /// 森林密度
        #[arg(long = "forest", default_value_t = 0.30)]
        forest: f64,
        /// 河流数
        #[arg(long = "rivers", default_value_t = 3)]
        rivers: u8,
        /// 区划数
        #[arg(long = "regions", default_value_t = 8)]
        regions: u8,
        /// NPC 城数
        #[arg(long = "cities", default_value_t = 5)]
        cities: u8,
        /// 输出 map.pkg 目录
        #[arg(long, default_value = "target/gen-map.pkg")]
        output: PathBuf,
    },
    /// Validate a map.pkg directory and print the report (M3 7.2).
    Validate {
        /// map.pkg directory path (chunks/ + config.json + entities.json + regions.json)
        path: PathBuf,
    },
    /// Export a map.pkg directory into a runtime directory (M3 7.3).
    Export {
        /// map.pkg directory path
        input: PathBuf,
        /// runtime output directory path
        output: PathBuf,
        /// Replace an existing output directory instead of failing
        #[arg(long)]
        overwrite: bool,
    },
}

#[derive(Subcommand)]
enum ChunkAction {
    /// 完整解码单个 chunk 文件并输出摘要信息
    Info {
        /// chunk 文件路径(c_%04d_%04d.bin)
        path: PathBuf,
    },
    /// 完整解码并校验一个或多个 chunk 文件
    Verify {
        /// chunk 文件路径列表
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
}

/// 读取文件字节并完整解码。
fn read_and_decode(path: &Path) -> Result<(Vec<u8>, Box<map_core::Chunk>), map_core::FormatError> {
    let bytes = std::fs::read(path)?;
    let chunk = map_core::decode(&bytes)?;
    Ok((bytes, chunk))
}

fn run_info(path: &Path) -> Result<(), map_core::FormatError> {
    let (bytes, chunk) = read_and_decode(path)?;
    // decode 成功即保证 bytes 至少含完整 header,直接按下标读取。
    let format_version = u16::from_le_bytes([bytes[OFF_VERSION], bytes[OFF_VERSION + 1]]);
    let crc = u32::from_le_bytes([
        bytes[OFF_CRC32],
        bytes[OFF_CRC32 + 1],
        bytes[OFF_CRC32 + 2],
        bytes[OFF_CRC32 + 3],
    ]);
    println!("magic: MAPC");
    println!("format_version: {format_version}");
    println!("cx: {}", chunk.coord.cx);
    println!("cy: {}", chunk.coord.cy);
    println!("crc32: {crc:#010x}");
    println!("tiles: {}", map_core::TILES_PER_CHUNK);
    Ok(())
}

fn run_verify(paths: &[PathBuf]) -> ExitCode {
    let mut all_ok = true;
    for path in paths {
        match read_and_decode(path) {
            Ok(_) => println!("OK {}", path.display()),
            Err(err) => {
                all_ok = false;
                println!("FAIL {}: {err}", path.display());
            }
        }
    }
    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// 生成地图并写入 map.pkg 目录;返回 (chunk 数, 实体数, 区划数)。
fn generate_and_write(config: &GenConfig, output: &Path) -> Result<(usize, usize, usize), String> {
    let map = generate_map(config).map_err(|e| e.to_string())?;
    // 重建 chunks/ 目录,避免上次生成(不同尺寸)的残留文件污染。
    let chunks_dir = output.join("chunks");
    if chunks_dir.exists() {
        std::fs::remove_dir_all(&chunks_dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&chunks_dir).map_err(|e| e.to_string())?;
    for chunk in &map.chunks {
        let path = chunks_dir.join(map_core::chunk_file_name(chunk.coord));
        map_core::write_chunk(&path, chunk).map_err(|e| e.to_string())?;
    }
    write_json_file(&output.join("config.json"), config)?;
    write_json_file(
        &output.join("entities.json"),
        &EntitiesFile {
            entities: map.entities.clone(),
        },
    )?;
    write_json_file(
        &output.join("regions.json"),
        &RegionsFile {
            regions: map.regions.clone(),
        },
    )?;
    Ok((map.chunks.len(), map.entities.len(), map.regions.len()))
}

/// 写 JSON 文件(pretty,UTF-8)。
fn write_json_file<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn run_generate(config: &GenConfig, output: &Path) -> ExitCode {
    match generate_and_write(config, output) {
        Ok((chunks, entities, region_n)) => {
            println!("generated {chunks} chunks, {entities} entities, {region_n} regions");
            println!("output: {}", output.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// A map.pkg directory loaded into memory for validation.
struct LoadedMap {
    chunks: Vec<Box<map_core::Chunk>>,
    entities: Vec<Entity>,
    regions: Vec<Region>,
    config: GenConfig,
}

/// Reads a map.pkg directory: config.json + chunks/*.bin + optional
/// entities.json / regions.json (missing JSON files yield empty lists).
fn load_pkg(path: &Path) -> Result<LoadedMap, String> {
    let config_text = std::fs::read_to_string(path.join("config.json"))
        .map_err(|e| format!("read config.json: {e}"))?;
    let config: GenConfig =
        serde_json::from_str(&config_text).map_err(|e| format!("parse config.json: {e}"))?;
    let chunks_dir = path.join("chunks");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&chunks_dir).map_err(|e| format!("read chunks/: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".bin") {
            names.push(name);
        }
    }
    let chunks_x = usize::from(config.width / map_core::CHUNK_SIZE);
    let chunks_y = usize::from(config.height / map_core::CHUNK_SIZE);
    let expected = chunks_x * chunks_y;
    if names.len() != expected {
        return Err(format!(
            "chunk count mismatch: found {} files, expected {expected}",
            names.len()
        ));
    }
    let mut slots: Vec<Option<Box<map_core::Chunk>>> = vec![None; expected];
    for name in &names {
        let coord =
            map_core::parse_chunk_file_name(name).map_err(|e| format!("file name {name}: {e}"))?;
        let idx = usize::from(coord.cy) * chunks_x + usize::from(coord.cx);
        if idx >= expected {
            return Err(format!(
                "chunk {name} lies outside the configured map bounds"
            ));
        }
        if slots[idx].is_some() {
            return Err(format!("duplicate chunk file {name}"));
        }
        let chunk = map_core::read_chunk(&chunks_dir.join(name))
            .map_err(|e| format!("read {name}: {e}"))?;
        slots[idx] = Some(chunk);
    }
    let chunks = slots
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| "chunk grid incomplete".to_string())?;
    let entities = read_entities(&path.join("entities.json"))?;
    let regions = read_regions(&path.join("regions.json"))?;
    Ok(LoadedMap {
        chunks,
        entities,
        regions,
        config,
    })
}

fn read_entities(path: &Path) -> Result<Vec<Entity>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("read entities.json: {e}"))?;
    let file: EntitiesFile =
        serde_json::from_str(&text).map_err(|e| format!("parse entities.json: {e}"))?;
    Ok(file.entities)
}

fn read_regions(path: &Path) -> Result<Vec<Region>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("read regions.json: {e}"))?;
    let file: RegionsFile =
        serde_json::from_str(&text).map_err(|e| format!("parse regions.json: {e}"))?;
    Ok(file.regions)
}

/// Prints a human-readable validation report.
fn print_report(report: &ValidationReport) {
    let stats = &report.stats;
    println!(
        "validation: {}",
        if report.passed { "PASSED" } else { "FAILED" }
    );
    println!(
        "tiles: {}, passable ratio: {:.4}, regions: {}, entities: {}",
        stats.total_tiles, stats.passable_ratio, stats.region_count, stats.entity_count
    );
    for (name, count) in &stats.terrain_counts {
        if *count > 0 {
            println!("terrain {name}: {count}");
        }
    }
    println!(
        "errors: {}, warnings: {}",
        report.errors.len(),
        report.warnings.len()
    );
    for issue in report.errors.iter().chain(report.warnings.iter()) {
        let tag = if issue.severity == map_core::validate::SEVERITY_ERROR {
            "[ERROR]"
        } else {
            "[WARN]"
        };
        println!("{tag} [{}] {}", issue.category, issue.message);
        for (x, y) in issue.tiles.iter().take(8) {
            println!("    at ({x}, {y})");
        }
    }
}

fn run_validate(path: &Path) -> ExitCode {
    let map = match load_pkg(path) {
        Ok(map) => map,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    match validate_map(
        &map.chunks,
        &map.entities,
        &map.regions,
        map.config.width,
        map.config.height,
    ) {
        Ok(report) => {
            print_report(&report);
            if report.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("validation failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_export(input: &Path, output: &Path, overwrite: bool) -> ExitCode {
    let config = map_core::export::ExportConfig {
        input_dir: input.display().to_string(),
        output_dir: output.display().to_string(),
        overwrite,
    };
    match map_core::export::export_map(&config) {
        Ok(result) => {
            println!("exported {} chunks", result.chunk_count);
            println!("manifest: {}", result.manifest_path);
            println!("entities: {}", result.entities_path);
            println!("regions: {}", result.regions_path);
            println!("minimap: {}", result.minimap_path);
            for warning in &result.warnings {
                println!("[WARN] {warning}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Chunk { action } => match action {
            ChunkAction::Info { path } => match run_info(&path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::from(2)
                }
            },
            ChunkAction::Verify { paths } => run_verify(&paths),
        },
        Command::Generate {
            seed,
            width,
            height,
            sea_level,
            mountain,
            forest,
            rivers,
            regions,
            cities,
            output,
        } => {
            let config = GenConfig {
                seed,
                width,
                height,
                sea_level,
                mountain_level: mountain,
                forest_density: forest,
                river_count: rivers,
                region_count: regions,
                city_count: cities,
            };
            run_generate(&config, &output)
        }
        Command::Validate { path } => run_validate(&path),
        Command::Export {
            input,
            output,
            overwrite,
        } => run_export(&input, &output, overwrite),
    }
}
