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
  factions_path: string;
  minimap_path: string;
  warnings: string[];
}
// ===== M6: 势力配置 wire 类型 =====

/** 外交状态。 */
export type DiplomacyStatusWire = "neutral" | "ally" | "hostile";

/** 外交关系条目。 */
export interface DiplomacyEntryWire {
  target_faction_id: number;
  status: DiplomacyStatusWire;
}

/** AI 行为蓝图。 */
export type AiBlueprintWire = "none" | "aggressive" | "builder" | "turtle";

/** 势力初始资源。 */
export interface FactionResourcesWire {
  food: number;
  wood: number;
  stone: number;
  iron: number;
}

// ===== M6 修复:实体 wire 类型(对应 map-core Entity,entities.json schema) =====

/** map-core 实体种类(snake_case,对应 Rust EntityKind)。 */
export type EntityKindWire =
  | "main_city"
  | "sub_city"
  | "npc_city"
  | "pass"
  | "ferry"
  | "bandit"
  | "resource"
  | "spawn"
  | "county"
  | "prefecture"
  | "state_capital"
  | "luoyang";

/** Rust map-core Entity(entities.json schema,M6 修复 P1-6)。 */
export interface EntityWire {
  id: number;
  kind: EntityKindWire;
  x: number;
  y: number;
  /** 占地相对偏移 [[dx, dy], ...],含 [0,0]。 */
  footprint: [number, number][];
  /** 初始归属势力 id,0 = 无主(M6 §4.3)。 */
  owner: number;
  props: Record<string, string>;
}

/** 势力(对应 map-core Faction)。 */
export interface FactionWire {
  id: number;
  name: string;
  color: [number, number, number];
  start_pos: [number, number];
  start_resources: FactionResourcesWire;
  ai_blueprint: AiBlueprintWire;
  diplomacy: DiplomacyEntryWire[];
  props: Record<string, string>;
}
// ===== M8: 胜利条件 + 事件 wire 类型 =====

/** 胜利条件。 */
export type VictoryConditionWire =
  | { type: "occupy_luoyang" }
  | { type: "eliminate_all" }
  | { type: "resource_target"; food: number; wood: number; stone: number; iron: number }
  | { type: "control_tiles"; count: number }
  | { type: "control_cities"; count: number }
  | { type: "time_score"; max_ticks: number; tile_score: number; city_score: number; resource_score: number };

/** 胜利模式。 */
export type VictoryModeWire = "any" | "all";

/** 胜利配置。 */
export interface VictoryConfigWire {
  conditions: VictoryConditionWire[];
  mode: VictoryModeWire;
}

/** 事件触发条件。 */
export type EventTriggerWire =
  | { type: "on_tick"; tick: number }
  | { type: "on_interval"; every_ticks: number; start_tick: number }
  | { type: "on_occupy"; faction_id: number; region_id: number; min_tiles: number }
  | { type: "on_city_capture"; entity_id: number; new_faction_id: number }
  | { type: "on_resource_threshold"; faction_id: number; resource: string; threshold: number; above: boolean };

/** 事件动作。 */
export type EventActionWire =
  | { type: "change_diplomacy"; faction_a: number; faction_b: number; new_status: string }
  | { type: "spawn_rebels"; x: number; y: number; count: number; strength: number }
  | { type: "flood"; center_x: number; center_y: number; radius: number; new_terrain: number }
  | { type: "modify_resources"; faction_id: number; food: number; wood: number; stone: number; iron: number }
  | { type: "modify_city"; entity_id: number; hp_delta: number; garrison_delta: number }
  | { type: "show_message"; text: string };

/** 游戏事件。 */
export interface GameEventWire {
  id: number;
  name: string;
  trigger: EventTriggerWire;
  actions: EventActionWire[];
  once: boolean;
  enabled: boolean;
}

// ===== M10: Sandbox (试玩) wire 类型 =====

/** 玩家快照。 */
export interface PlayerSnapshotWire {
  id: number;
  name: string;
  faction_id: number;
  x: number;
  y: number;
  is_moving: boolean;
}

/** 势力快照。 */
export interface FactionSnapshotWire {
  id: number;
  name: string;
  color: [number, number, number];
  controlled_tiles: number;
  food: number;
}

/** Sandbox 全局快照。 */
export interface SandboxSnapshotWire {
  tick: number;
  running: boolean;
  players: PlayerSnapshotWire[];
  factions: FactionSnapshotWire[];
  occupied_count: number;
  game_over: boolean;
}

/** Tick 结果。 */
export interface TickResultWire {
  tick: number;
  game_over: boolean;
}

/** 占地结果。 */
export type OccupyResultWire =
  | "success"
  | "not_passable"
  | { already_occupied: number }
  | "out_of_bounds";

/** 行军结果。 */
export type MoveResultWire =
  | { path_found: [number, number][] }
  | "no_path"
  | "already_moving";
// ===== M12: 平衡分析 wire 类型 =====

/** 势力平衡分析结果。 */
export interface FactionBalanceWire {
  faction_ids: number[];
  distance_matrix: number[][];
  avg_distance: number;
  min_distance: number;
  max_distance: number;
  distance_balance_score: number;
  resource_balance_score: number;
  overall_score: number;
}

/** 扩张模拟结果。 */
export interface ExpansionResultWire {
  faction_tiles: [number, number][];
  conflict_count: number;
  heatmap_path: string;
  round_heatmap_path: string;
}

/** 城池可达性结果。 */
export interface CityReachabilityWire {
  total_cities: number;
  reachable_pairs: number;
  unreachable_count: number;
}
