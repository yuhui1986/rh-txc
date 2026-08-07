// Tauri command 封装(M1 §4.2)。Tauri 自动做 mapDir ↔ map_dir 命名转换。

import { invoke } from "@tauri-apps/api/core";
import type {
  ChunkDataWire,
  ExportSummaryWire,
  GenerateParamsWire,
  GenerateSummaryWire,
  MapPkgResultWire,
  ValidateReportWire,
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