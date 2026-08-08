// Tauri command 封装(M1 §4.2)。Tauri 自动做 mapDir ↔ map_dir 命名转换。

import { invoke } from "@tauri-apps/api/core";
import type {
  ChunkDataWire,
  EntityWire,
  ExportSummaryWire,
  FactionWire,
  GenerateParamsWire,
  GenerateSummaryWire,
  MapPkgResultWire,
  ValidateReportWire,
  VictoryConfigWire,
  GameEventWire,
} from "./types";

/** 列出 map.pkg 下所有 chunk 坐标。 */
export function listChunks(mapDir: string): Promise<[number, number][]> {
  return invoke("list_chunks", { mapDir });
}

/** 加载单个 chunk。 */
export function loadChunk(
  mapDir: string,
  cx: number,
  cy: number,
): Promise<ChunkDataWire> {
  return invoke("load_chunk", { mapDir, cx, cy });
}

/** 加载整个 map.pkg。 */
export function loadMapPkg(mapDir: string): Promise<MapPkgResultWire> {
  return invoke("load_map_pkg", { mapDir });
}

/** M3-T5:生成地图并写出 map.pkg 目录。 */
export function generateMap(
  params: GenerateParamsWire,
): Promise<GenerateSummaryWire> {
  return invoke("generate_map", { params });
}

/** M3-T5:校验 map.pkg 目录,返回完整报告。 */
export function validateMap(mapDir: string): Promise<ValidateReportWire> {
  return invoke("validate_map", { mapDir });
}

/** M3-T5:导出 runtime 目录(manifest/entities/regions/minimap + chunks)。 */
export function exportMap(
  inputDir: string,
  outputDir: string,
  overwrite: boolean,
): Promise<ExportSummaryWire> {
  return invoke("export_map", { inputDir, outputDir, overwrite });
}
// ===== M6: 势力配置 commands =====

/** 列出 map.pkg 下的所有势力。 */
export function listFactions(mapDir: string): Promise<FactionWire[]> {
  return invoke("list_factions", { mapDir });
}

/** 保存势力列表到 factions.json。 */
export function saveFactions(
  mapDir: string,
  factions: FactionWire[],
): Promise<void> {
  return invoke("save_factions", { mapDir, factions });
}

/** 加载势力列表。 */
export function loadFactions(mapDir: string): Promise<FactionWire[]> {
  return invoke("load_factions", { mapDir });
}
// ===== M6 修复:实体读写 commands(P1-6 实体持久化通路) =====

/** 加载 map.pkg 下的 entities.json(缺失时为空列表)。 */
export function loadEntities(mapDir: string): Promise<EntityWire[]> {
  return invoke("load_entities", { mapDir });
}

/** 保存实体列表到 map.pkg 的 entities.json。 */
export function saveEntities(
  mapDir: string,
  entities: EntityWire[],
): Promise<void> {
  return invoke("save_entities", { mapDir, entities });
}

// ===== M8: 胜利条件 + 事件 commands =====

/** 加载 victory.json(可选)。 */
export function loadVictory(mapDir: string): Promise<VictoryConfigWire | null> {
  return invoke("load_victory", { mapDir });
}

/** 保存 victory.json。 */
export function saveVictory(
  mapDir: string,
  config: VictoryConfigWire,
): Promise<void> {
  return invoke("save_victory", { mapDir, config });
}

/** 加载 events.json(可选)。 */
export function loadEvents(mapDir: string): Promise<GameEventWire[]> {
  return invoke("load_events", { mapDir });
}

/** 保存 events.json。 */
export function saveEvents(
  mapDir: string,
  events: GameEventWire[],
): Promise<void> {
  return invoke("save_events", { mapDir, events });
}

// ===== M10: Sandbox (试玩) commands =====

import type {
  SandboxSnapshotWire,
  TickResultWire,
  OccupyResultWire,
  MoveResultWire,
} from "./types";

/** 启动 sandbox 试玩。 */
export function sandboxStart(
  mapDir: string,
  factionId: number,
): Promise<SandboxSnapshotWire> {
  return invoke("sandbox_start", { mapDir, factionId });
}

/** 执行一个 tick。 */
export function sandboxTick(): Promise<TickResultWire> {
  return invoke("sandbox_tick");
}

/** 占地。 */
export function sandboxOccupy(x: number, y: number): Promise<OccupyResultWire> {
  return invoke("sandbox_occupy", { x, y });
}

/** 行军。 */
export function sandboxMove(
  targetX: number,
  targetY: number,
): Promise<MoveResultWire> {
  return invoke("sandbox_move", { targetX, targetY });
}

/** 暂停。 */
export function sandboxPause(): Promise<SandboxSnapshotWire> {
  return invoke("sandbox_pause");
}

/** 恢复。 */
export function sandboxResume(): Promise<SandboxSnapshotWire> {
  return invoke("sandbox_resume");
}

/** 重置。 */
export function sandboxReset(): Promise<SandboxSnapshotWire> {
  return invoke("sandbox_reset");
}

/** 获取快照。 */
export function sandboxSnapshot(): Promise<SandboxSnapshotWire> {
  return invoke("sandbox_snapshot");
}

/** 设置自动 tick。 */
export function sandboxSetAutoTick(
  enabled: boolean,
  intervalMs: number,
): Promise<void> {
  return invoke("sandbox_set_auto_tick", { enabled, intervalMs });
}
// ===== M12: 平衡分析 commands =====

/** M12: 势力平衡分析。 */
export function analyzeFactionBalance(
  mapDir: string,
  factionsJson: string,
): Promise<import("./types").FactionBalanceWire> {
  return invoke("analyze_faction_balance", { mapDir, factionsJson });
}

/** M12: 扩张模拟。 */
export function simulateExpansion(
  mapDir: string,
  factionsJson: string,
  maxRounds: number,
  outputDir: string,
): Promise<import("./types").ExpansionResultWire> {
  return invoke("simulate_expansion_cmd", { mapDir, factionsJson, maxRounds, outputDir });
}

/** M12: 城池可达性检查。 */
export function checkCityReachability(
  mapDir: string,
): Promise<import("./types").CityReachabilityWire> {
  return invoke("check_city_reachability_cmd", { mapDir });
}

// ===== M13: Workshop commands =====

export interface MapEntryWire {
  id: string;
  name: string;
  description: string;
  author: string;
  version: string;
  created_at: string;
  updated_at: string;
  tags: string[];
  thumbnail_path: string;
  map_dir: string;
  average_score: number;
  total_ratings: number;
  map_width: number;
  map_height: number;
  faction_count: number;
  difficulty: string;
}

export interface MapRatingWire {
  user: string;
  score: number;
  comment: string;
  created_at: string;
}

/** Initialize workshop. */
export function workshopInit(workshopDir: string): Promise<void> {
  return invoke("workshop_init", { workshopDir });
}

/** List all maps, sorted. */
export function workshopList(sortBy: string): Promise<MapEntryWire[]> {
  return invoke("workshop_list", { sortBy });
}

/** Search maps by query. */
export function workshopSearch(query: string): Promise<MapEntryWire[]> {
  return invoke("workshop_search", { query });
}

/** Import a .slgmap file into workshop. */
export function workshopImport(filePath: string): Promise<MapEntryWire> {
  return invoke("workshop_import", { filePath });
}

/** Export a map as .slgmap. */
export function workshopExport(mapId: string, outputPath: string): Promise<void> {
  return invoke("workshop_export", { mapId, outputPath });
}

/** Delete a map from workshop. */
export function workshopDelete(mapId: string): Promise<void> {
  return invoke("workshop_delete", { mapId });
}

/** Rate a map. */
export function workshopRate(mapId: string, score: number, comment: string): Promise<void> {
  return invoke("workshop_rate", { mapId, score, comment });
}

/** Get ratings for a map. */
export function workshopGetRatings(mapId: string): Promise<MapRatingWire[]> {
  return invoke("workshop_get_ratings", { mapId });
}