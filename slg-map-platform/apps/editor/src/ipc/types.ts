// Tauri command 的 wire 数据类型(M1 §4.1 对应物)。

/** Rust ChunkData:region 为 u16 LE 字节流(8192 个字节)。 */
export interface ChunkDataWire {
  cx: number;
  cy: number;
  terrain: number[];
  feature: number[];
  level: number[];
  resource: number[];
  region: number[];
  elevation: number[];
  flags: number[];
}

/** Rust MapInfo。 */
export interface MapInfoWire {
  width: number;
  height: number;
  chunks_x: number;
  chunks_y: number;
  chunk_count: number;
}

/** Rust MapPkgResult(load_map_pkg 返回)。 */
export interface MapPkgResultWire {
  info: MapInfoWire;
  chunks: ChunkDataWire[];
}

// ===== M3-T5:生成/校验/导出 commands 的 wire 类型 =====

/** generate_map 入参(字段名与 Rust GenConfig 一致)。 */
export interface GenerateParamsWire {
  seed: number;
  width: number;
  height: number;
  sea_level: number;
  mountain_level: number;
  forest_density: number;
  river_count: number;
  region_count: number;
  city_count: number;
  /** 输出 map.pkg 目录。 */
  output_dir: string;
}

/** generate_map 返回值。 */
export interface GenerateSummaryWire {
  chunk_count: number;
  entity_count: number;
  region_count: number;
  output_dir: string;
}

/** 校验问题(对应 map-core ValidationIssue,M3 §5.1)。 */
export interface ValidationIssueWire {
  category: string;
  severity: string;
  message: string;
  /** 关联 tile 坐标 [x, y] 列表。 */
  tiles: [number, number][];
}

/** 校验统计(对应 map-core MapStats)。 */
export interface MapStatsWire {
  total_tiles: number;
  passable_ratio: number;
  region_count: number;
  entity_count: number;
  terrain_counts: [string, number][];
}

/** validate_map 返回值。 */
export interface ValidateReportWire {
  passed: boolean;
  errors: ValidationIssueWire[];
  warnings: ValidationIssueWire[];
  stats: MapStatsWire;
}

/** export_map 返回值(对应 map-core ExportResult)。 */
export interface ExportSummaryWire {
  chunk_count: number;
  manifest_path: string;
  entities_path: string;
  regions_path: string;
  minimap_path: string;
  warnings: string[];
}