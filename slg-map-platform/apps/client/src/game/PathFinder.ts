// 客户端寻路编排(M4-T3,设计 §4.2 / §7):
// 右键目标点 → 计算搜索区域(包围盒外扩 8 chunk + clamp)→ 由驻留 chunk 数据
// 拼通行 flags → WASM A*(wasm_find_path)→ 返回路径与代价。
// 边界重试(§4.2.1):触达区域边界未达终点时,区域再外扩 8 chunk 重试,最多 2 次。

import { CHUNK_SIZE } from "../canvas/ChunkRenderer";
import { wasm_find_path } from "../wasm/pkg/map_core.js";
import type { ChunkLoader } from "./ChunkLoader";

/** 搜索区域(tile 坐标,半开 [x, x+w) × [y, y+h))。 */
export interface SearchRegion {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** 寻路结果:found=false 时 path 为空、error 为用户可读中文说明。 */
export interface PathResult {
  found: boolean;
  path: Array<[number, number]>;
  cost: number;
  error?: string;
}

/** wasm_find_path 签名投影(可注入,测试用假实现替换)。 */
export type FindPathImpl = (
  regionX: number,
  regionY: number,
  regionW: number,
  regionH: number,
  flagsData: Uint8Array,
  startX: number,
  startY: number,
  endX: number,
  endY: number,
) => Uint16Array;

/** §4.2.1:初始区域 = 起终点包围盒外扩 8 chunk。 */
export const REGION_PAD_CHUNKS = 8;
/** §4.2.1:边界触达最大重试次数。 */
export const MAX_BOUNDARY_RETRIES = 2;

const COST_STRAIGHT = 10;
const COST_DIAGONAL = 14;

/**
 * 计算搜索区域(§4.2.1):起终点包围盒 ± (8 + extraPadChunks) chunk,
 * clamp 到地图范围;返回半开 tile 矩形。
 */
export function computeSearchRegion(
  startX: number,
  startY: number,
  endX: number,
  endY: number,
  mapWidthTiles: number,
  mapHeightTiles: number,
  extraPadChunks = 0,
): SearchRegion {
  const pad = (REGION_PAD_CHUNKS + extraPadChunks) * CHUNK_SIZE;
  const x0 = Math.max(0, Math.min(startX, endX) - pad);
  const y0 = Math.max(0, Math.min(startY, endY) - pad);
  const x1 = Math.min(mapWidthTiles, Math.max(startX, endX) + pad + 1);
  const y1 = Math.min(mapHeightTiles, Math.max(startY, endY) + pad + 1);
  return { x: x0, y: y0, w: Math.max(1, x1 - x0), h: Math.max(1, y1 - y0) };
}

/**
 * 由 ChunkLoader 数据拼区域通行 flags(行主序,bit0=1 可通行,§4.2)。
 * 尚未加载的 chunk 经 loadChunk 按需拉取;任一 chunk 拉取失败返回 null。
 */
export async function buildRegionFlags(
  loader: ChunkLoader,
  region: SearchRegion,
): Promise<Uint8Array | null> {
  const { x, y, w, h } = region;
  const flags = new Uint8Array(w * h);
  const cx0 = Math.floor(x / CHUNK_SIZE);
  const cy0 = Math.floor(y / CHUNK_SIZE);
  const cx1 = Math.floor((x + w - 1) / CHUNK_SIZE);
  const cy1 = Math.floor((y + h - 1) / CHUNK_SIZE);
  for (let cy = cy0; cy <= cy1; cy++) {
    for (let cx = cx0; cx <= cx1; cx++) {
      const chunk = await loader.loadChunk(cx, cy);
      if (!chunk) {
        return null;
      }
      const copyX0 = Math.max(x, cx * CHUNK_SIZE);
      const copyX1 = Math.min(x + w, (cx + 1) * CHUNK_SIZE);
      const copyY0 = Math.max(y, cy * CHUNK_SIZE);
      const copyY1 = Math.min(y + h, (cy + 1) * CHUNK_SIZE);
      for (let ty = copyY0; ty < copyY1; ty++) {
        const src = (ty - cy * CHUNK_SIZE) * CHUNK_SIZE + (copyX0 - cx * CHUNK_SIZE);
        const dst = (ty - y) * w + (copyX0 - x);
        const len = copyX1 - copyX0;
        for (let i = 0; i < len; i++) {
          flags[dst + i] = chunk.flags[src + i] & 1;
        }
      }
    }
  }
  return flags;
}

/** 平坦数组 [x0,y0,...] → 坐标点序列。 */
export function decodeFlatPath(raw: Uint16Array): Array<[number, number]> {
  const path: Array<[number, number]> = [];
  for (let i = 0; i + 1 < raw.length; i += 2) {
    path.push([raw[i], raw[i + 1]]);
  }
  return path;
}

/** 路径代价:直行 10 / 对角 14(与 map-core 一致,§7.2)。 */
export function computePathCost(path: Array<[number, number]>): number {
  let cost = 0;
  for (let i = 1; i < path.length; i++) {
    const dx = Math.abs(path[i][0] - path[i - 1][0]);
    const dy = Math.abs(path[i][1] - path[i - 1][1]);
    cost += dx !== 0 && dy !== 0 ? COST_DIAGONAL : COST_STRAIGHT;
  }
  return cost;
}

/** WASM 寻路错误(path_wasm.rs PathError)→ 用户可读中文。 */
export function translatePathError(message: string): string {
  if (/start point[\s\S]*blocked/i.test(message)) {
    return "出发点被障碍物阻挡,无法行军";
  }
  if (/end point[\s\S]*blocked/i.test(message)) {
    return "目的地被障碍物阻挡,无法行军";
  }
  if (/is blocked/i.test(message)) {
    return "出发点或目的地被障碍物阻挡";
  }
  if (/outside the search region/i.test(message)) {
    return "出发点或目的地超出寻路区域";
  }
  if (/region boundary/i.test(message)) {
    return "寻路区域不足,请选择更近的目的地";
  }
  if (/no path found/i.test(message)) {
    return "未找到可用路径(目的地可能被障碍封锁)";
  }
  if (/node expansion limit/i.test(message)) {
    return "寻路计算量过大,请选择更近的目的地";
  }
  return "寻路失败";
}

/** 寻路编排器:区域计算 → flags 拼装 → WASM A*(含边界重试,§4.2.1)。 */
export class PathFinder {
  constructor(
    private readonly loader: ChunkLoader,
    private readonly mapWidthTiles: number,
    private readonly mapHeightTiles: number,
    private readonly findPathImpl: FindPathImpl = wasm_find_path,
  ) {}

  async findPath(startX: number, startY: number, endX: number, endY: number): Promise<PathResult> {
    const sx = Math.round(startX);
    const sy = Math.round(startY);
    const ex = Math.round(endX);
    const ey = Math.round(endY);
    for (let attempt = 0; attempt <= MAX_BOUNDARY_RETRIES; attempt++) {
      const region = computeSearchRegion(
        sx,
        sy,
        ex,
        ey,
        this.mapWidthTiles,
        this.mapHeightTiles,
        attempt * REGION_PAD_CHUNKS,
      );
      const flags = await buildRegionFlags(this.loader, region);
      if (!flags) {
        return { found: false, path: [], cost: 0, error: "寻路区域 chunk 数据加载失败,请稍后重试" };
      }
      let raw: Uint16Array;
      try {
        raw = this.findPathImpl(region.x, region.y, region.w, region.h, flags, sx, sy, ex, ey);
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        if (/region boundary/i.test(message) && attempt < MAX_BOUNDARY_RETRIES) {
          continue; // 扩大区域重试(§4.2.1)
        }
        return { found: false, path: [], cost: 0, error: translatePathError(message) };
      }
      const path = decodeFlatPath(raw);
      return { found: true, path, cost: computePathCost(path) };
    }
    // 防御性兜底:循环内各分支均已返回。
    return { found: false, path: [], cost: 0, error: "寻路区域已扩至地图边界仍无法到达目的地" };
  }
}