//! 地图生成/校验/导出 commands(M3 §9-T5)。
//!
//! 三个命令均为 map-core 能力的薄封装:generate_map 生成并写出 map.pkg,
//! validate_map 载入 map.pkg 并跑校验管线,export_map 调用导出管线。
//! 错误统一转 String,直接展示在编辑器 UI。

use std::path::Path;

use serde::{Deserialize, Serialize};

use map_core::entity::{EntitiesFile, Entity, Region, RegionsFile};
use map_core::gen::GenConfig;
use map_core::{chunk_file_name, parse_chunk_file_name, read_chunk, write_chunk, CHUNK_SIZE};

/// generate_map 的前端入参(字段名与 GenConfig 一致)。
#[derive(Deserialize)]
pub struct GenerateParams {
    pub seed: u64,
    pub width: u16,
    pub height: u16,
    pub sea_level: f64,
    pub mountain_level: f64,
    pub forest_density: f64,
    pub river_count: u8,
    pub region_count: u8,
    pub city_count: u8,
    /// 输出 map.pkg 目录。
    pub output_dir: String,
}

/// generate_map 返回值。
#[derive(Serialize)]
pub struct GenerateSummary {
    pub chunk_count: usize,
    pub entity_count: usize,
    pub region_count: usize,
    pub output_dir: String,
}

/// 生成地图并写出 map.pkg 目录(chunks/ + config.json + entities.json +
/// regions.json,布局与 map-cli generate 输出一致)。
#[tauri::command]
pub fn generate_map(params: GenerateParams) -> Result<GenerateSummary, String> {
    let config = GenConfig {
        seed: params.seed,
        width: params.width,
        height: params.height,
        sea_level: params.sea_level,
        mountain_level: params.mountain_level,
        forest_density: params.forest_density,
        river_count: params.river_count,
        region_count: params.region_count,
        city_count: params.city_count,
    };
    let map = map_core::gen::generate_map(&config).map_err(|e| format!("地图生成失败: {e}"))?;
    let output = super::resolve_output_dir(&params.output_dir)?;
    let chunks_dir = output.join("chunks");
    if chunks_dir.exists() {
        std::fs::remove_dir_all(&chunks_dir).map_err(|e| format!("清理 chunks/ 目录失败: {e}"))?;
    }
    std::fs::create_dir_all(&chunks_dir).map_err(|e| format!("创建 chunks/ 目录失败: {e}"))?;
    for chunk in &map.chunks {
        let path = chunks_dir.join(chunk_file_name(chunk.coord));
        write_chunk(&path, chunk).map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
    }
    write_json(&output.join("config.json"), &config)?;
    write_json(
        &output.join("entities.json"),
        &EntitiesFile {
            entities: map.entities.clone(),
        },
    )?;
    write_json(
        &output.join("regions.json"),
        &RegionsFile {
            regions: map.regions.clone(),
        },
    )?;
    Ok(GenerateSummary {
        chunk_count: map.chunks.len(),
        entity_count: map.entities.len(),
        region_count: map.regions.len(),
        output_dir: params.output_dir,
    })
}

/// 校验问题(对应 map-core ValidationIssue,§5.1)。
#[derive(Serialize)]
pub struct ValidationIssueDto {
    pub category: String,
    pub severity: String,
    pub message: String,
    pub tiles: Vec<(u16, u16)>,
}

/// 校验统计(对应 map-core MapStats,§5.1)。
#[derive(Serialize)]
pub struct MapStatsDto {
    pub total_tiles: u64,
    pub passable_ratio: f64,
    pub region_count: u16,
    pub entity_count: usize,
    pub terrain_counts: Vec<(String, u64)>,
}

/// validate_map 返回值。
#[derive(Serialize)]
pub struct ValidateReportDto {
    pub passed: bool,
    pub errors: Vec<ValidationIssueDto>,
    pub warnings: Vec<ValidationIssueDto>,
    pub stats: MapStatsDto,
}

/// 载入 map.pkg(M3 布局)并执行校验管线。
///
/// 结构性错误(validate_map 返回 Err)转成单条错误的 FAILED 报告,
/// 便于前端列表展示;载入失败返回 Err。
#[tauri::command]
pub fn validate_map(map_dir: String) -> Result<ValidateReportDto, String> {
    let map_dir = super::resolve_existing_dir(&map_dir, "config.json")?
        .display()
        .to_string();
    let pkg = load_pkg(&map_dir)?;
    match map_core::validate::validate_map(
        &pkg.chunks,
        &pkg.entities,
        &pkg.regions,
        pkg.config.width,
        pkg.config.height,
    ) {
        Ok(report) => Ok(ValidateReportDto {
            passed: report.passed,
            errors: report.errors.iter().map(issue_dto).collect(),
            warnings: report.warnings.iter().map(issue_dto).collect(),
            stats: stats_dto(&report.stats),
        }),
        Err(err) => {
            let terrain = grid_u8(&pkg.chunks, pkg.config.width, pkg.config.height);
            let region = grid_u16(&pkg.chunks, pkg.config.width, pkg.config.height);
            let stats = map_core::validate::compute_stats(&terrain, &region, pkg.entities.len());
            Ok(ValidateReportDto {
                passed: false,
                errors: vec![ValidationIssueDto {
                    category: "structure".to_owned(),
                    severity: map_core::validate::SEVERITY_ERROR.to_owned(),
                    message: err.to_string(),
                    tiles: Vec::new(),
                }],
                warnings: Vec::new(),
                stats: stats_dto(&stats),
            })
        }
    }
}

/// export_map 返回值(对应 map-core ExportResult,§6.5)。
#[derive(Serialize)]
pub struct ExportSummary {
    pub chunk_count: usize,
    pub manifest_path: String,
    pub entities_path: String,
    pub regions_path: String,
    /// M6 §8:导出恒生成的 factions.json 路径(P2 透传)。
    pub factions_path: String,
    pub minimap_path: String,
    pub warnings: Vec<String>,
}

/// 导出 runtime:输入 map.pkg 目录,输出 runtime/ 目录(§6.1)。
#[tauri::command]
pub fn export_map(
    input_dir: String,
    output_dir: String,
    overwrite: bool,
) -> Result<ExportSummary, String> {
    // 相对路径多基准目录解析(M1 人工验证修复)。
    let input_dir = super::resolve_existing_dir(&input_dir, "config.json")?
        .display()
        .to_string();
    let output_dir = super::resolve_output_dir(&output_dir)?
        .display()
        .to_string();
    let result = map_core::export::export_map(&map_core::export::ExportConfig {
        input_dir,
        output_dir,
        overwrite,
    })
    .map_err(|e| e.to_string())?;
    Ok(ExportSummary {
        chunk_count: result.chunk_count,
        manifest_path: result.manifest_path,
        entities_path: result.entities_path,
        regions_path: result.regions_path,
        factions_path: result.factions_path,
        minimap_path: result.minimap_path,
        warnings: result.warnings,
    })
}

/// M3 布局的 map.pkg 载入结果。
struct LoadedPkg {
    config: GenConfig,
    /// 行主序(cy 外 cx 内)排列的 chunk 列表。
    chunks: Vec<Box<map_core::Chunk>>,
    entities: Vec<Entity>,
    regions: Vec<Region>,
}

/// 读取 map.pkg 目录:config.json + chunks/*.bin + 可选 entities.json /
/// regions.json(缺失按空列表),语义与 map-cli validate 的载入一致。
fn load_pkg(map_dir: &str) -> Result<LoadedPkg, String> {
    let path = Path::new(map_dir);
    let config_text = std::fs::read_to_string(path.join("config.json"))
        .map_err(|e| format!("读取 config.json 失败: {e}"))?;
    let config: GenConfig =
        serde_json::from_str(&config_text).map_err(|e| format!("解析 config.json 失败: {e}"))?;
    let chunks_dir = path.join("chunks");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&chunks_dir).map_err(|e| format!("读取 chunks/ 失败: {e}"))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".bin") {
            names.push(name);
        }
    }
    let chunks_x = usize::from(config.width / CHUNK_SIZE);
    let chunks_y = usize::from(config.height / CHUNK_SIZE);
    let expected = chunks_x * chunks_y;
    if names.len() != expected {
        return Err(format!(
            "chunk 数量不符:发现 {} 个文件,期望 {expected}",
            names.len()
        ));
    }
    let mut slots: Vec<Option<Box<map_core::Chunk>>> = vec![None; expected];
    for name in &names {
        let coord = parse_chunk_file_name(name).map_err(|e| format!("文件名 {name}: {e}"))?;
        let idx = usize::from(coord.cy) * chunks_x + usize::from(coord.cx);
        if idx >= expected {
            return Err(format!("chunk {name} 超出地图边界"));
        }
        if slots[idx].is_some() {
            return Err(format!("chunk 文件重复: {name}"));
        }
        let chunk =
            read_chunk(&chunks_dir.join(name)).map_err(|e| format!("读取 {name} 失败: {e}"))?;
        slots[idx] = Some(chunk);
    }
    let chunks = slots.into_iter().flatten().collect::<Vec<_>>();
    let entities = read_entities(&path.join("entities.json"))?;
    let regions = read_regions(&path.join("regions.json"))?;
    Ok(LoadedPkg {
        config,
        chunks,
        entities,
        regions,
    })
}

fn read_entities(path: &Path) -> Result<Vec<Entity>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("读取 entities.json 失败: {e}"))?;
    let file: EntitiesFile =
        serde_json::from_str(&text).map_err(|e| format!("解析 entities.json 失败: {e}"))?;
    Ok(file.entities)
}

fn read_regions(path: &Path) -> Result<Vec<Region>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("读取 regions.json 失败: {e}"))?;
    let file: RegionsFile =
        serde_json::from_str(&text).map_err(|e| format!("解析 regions.json 失败: {e}"))?;
    Ok(file.regions)
}

fn issue_dto(issue: &map_core::validate::ValidationIssue) -> ValidationIssueDto {
    ValidationIssueDto {
        category: issue.category.clone(),
        severity: issue.severity.clone(),
        message: issue.message.clone(),
        tiles: issue.tiles.clone(),
    }
}

fn stats_dto(stats: &map_core::validate::MapStats) -> MapStatsDto {
    MapStatsDto {
        total_tiles: stats.total_tiles,
        passable_ratio: stats.passable_ratio,
        region_count: stats.region_count,
        entity_count: stats.entity_count,
        terrain_counts: stats.terrain_counts.clone(),
    }
}

/// 将 chunk 的 terrain 层展开为行主序全图网格(仅用于 Err 分支补算统计)。
fn grid_u8(chunks: &[Box<map_core::Chunk>], width: u16, height: u16) -> Vec<u8> {
    let chunks_x = usize::from(width / CHUNK_SIZE);
    let size = usize::from(CHUNK_SIZE);
    let mut grid = vec![0u8; usize::from(width) * usize::from(height)];
    for ty in 0..usize::from(height) {
        let (cy, ly) = (ty / size, ty % size);
        for cx in 0..chunks_x {
            let chunk = &chunks[cy * chunks_x + cx];
            let src = ly * size;
            let dst = ty * usize::from(width) + cx * size;
            grid[dst..dst + size].copy_from_slice(&chunk.terrain[src..src + size]);
        }
    }
    grid
}

/// 将 chunk 的 region 层展开为行主序全图网格(仅用于 Err 分支补算统计)。
fn grid_u16(chunks: &[Box<map_core::Chunk>], width: u16, height: u16) -> Vec<u16> {
    let chunks_x = usize::from(width / CHUNK_SIZE);
    let size = usize::from(CHUNK_SIZE);
    let mut grid = vec![0u16; usize::from(width) * usize::from(height)];
    for ty in 0..usize::from(height) {
        let (cy, ly) = (ty / size, ty % size);
        for cx in 0..chunks_x {
            let chunk = &chunks[cy * chunks_x + cx];
            let src = ly * size;
            let dst = ty * usize::from(width) + cx * size;
            grid[dst..dst + size].copy_from_slice(&chunk.region[src..src + size]);
        }
    }
    grid
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("序列化 {} 失败: {e}", path.display()))?;
    std::fs::write(path, json).map_err(|e| format!("写入 {} 失败: {e}", path.display()))
}
