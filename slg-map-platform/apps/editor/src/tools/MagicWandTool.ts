// M2-T2: 魔棒选择工具（设计文档 §7.2）。
// 从点击位置 BFS 扩展到活跃图层值相同（容差内）的连通区域。
//
// 跨 chunk 行为（§7.2 明确）：BFS 可跨 chunk 边界扩散；边界检查使用全图坐标,
// visited 集合使用全图坐标键（y * width + x）而非 chunk 内偏移,不因 chunk 边界中断。

import type { TileCoord } from "../canvas/ViewportController";
import type { FillableLayer } from "../document/FillCommand";
import type { LayerKind } from "../document/LayerManager";
import { MapDocument } from "../document/MapDocument";
import type { TileRef } from "../document/MagicWandCommand";
import { CHUNK_SIZE } from "../utils/constants";

export interface SelectionResult {
  tiles: TileRef[];
}

const DIRS4: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [-1, 0],
  [0, 1],
  [0, -1],
];
const DIRS8: ReadonlyArray<readonly [number, number]> = [
  ...DIRS4,
  [1, 1],
  [1, -1],
  [-1, 1],
  [-1, -1],
];

export class MagicWandTool {
  constructor(
    /** 容差（默认 0 = 精确匹配）。 */
    private readonly tolerance = 0,
    /** 连通方式（默认 4 邻域）。 */
    private readonly connectivity: 4 | 8 = 4,
  ) {}

  onMouseDown(
    tile: TileCoord,
    doc: MapDocument,
    layer: LayerKind,
  ): SelectionResult {
    if (layer === "entity") {
      return { tiles: [] };
    }
    const { width, height } = doc.info;
    if (!MagicWandTool.inBounds(tile.x, tile.y, width, height)) {
      return { tiles: [] };
    }
    const refValue = this.valueAt(tile.x, tile.y, doc, layer);
    if (refValue === null) {
      return { tiles: [] };
    }
    // visited 使用全图坐标键（禁令:不用 chunk 内偏移）。
    const visited = new Set<number>();
    const tiles: TileRef[] = [];
    const queue: number[] = [];
    const seedKey = tile.y * width + tile.x;
    visited.add(seedKey);
    queue.push(seedKey);
    const dirs = this.connectivity === 8 ? DIRS8 : DIRS4;
    while (queue.length > 0) {
      const key = queue.pop()!;
      const x = key % width;
      const y = Math.floor(key / width);
      const cx = Math.floor(x / CHUNK_SIZE);
      const cy = Math.floor(y / CHUNK_SIZE);
      tiles.push({ cx, cy, tx: x - cx * CHUNK_SIZE, ty: y - cy * CHUNK_SIZE });
      for (const [dx, dy] of dirs) {
        const nx = x + dx;
        const ny = y + dy;
        // 边界检查以全图坐标为准,跨 chunk 不中断扩散。
        if (!MagicWandTool.inBounds(nx, ny, width, height)) {
          continue;
        }
        const nk = ny * width + nx;
        if (visited.has(nk)) {
          continue;
        }
        visited.add(nk);
        const v = this.valueAt(nx, ny, doc, layer);
        if (v !== null && Math.abs(v - refValue) <= this.tolerance) {
          queue.push(nk);
        }
      }
    }
    return { tiles };
  }

  private static inBounds(x: number, y: number, width: number, height: number): boolean {
    return x >= 0 && y >= 0 && x < width && y < height;
  }

  /** 读取全图坐标处的图层值;chunk 缺失返回 null。passability 读 flags bit0。 */
  private valueAt(
    x: number,
    y: number,
    doc: MapDocument,
    layer: FillableLayer,
  ): number | null {
    const cx = Math.floor(x / CHUNK_SIZE);
    const cy = Math.floor(y / CHUNK_SIZE);
    const chunk = doc.getChunk(cx, cy);
    if (!chunk) {
      return null;
    }
    const arr = doc.layerArray(chunk, layer);
    const v = arr[MapDocument.tileIndex(x - cx * CHUNK_SIZE, y - cy * CHUNK_SIZE)];
    return layer === "passability" ? v & 1 : v;
  }
}