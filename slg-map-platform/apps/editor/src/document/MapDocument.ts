// 地图数据容器(M1 §5)。

import type { ChunkDataWire, MapInfoWire } from "../ipc/types";
import type { LayerKind } from "./LayerManager";
import { CHUNK_SIZE } from "../utils/constants";

/** 前端 chunk tile 数据(typed array,region 已还原为 Uint16Array)。 */
export interface ChunkTileData {
  cx: number;
  cy: number;
  terrain: Uint8Array;
  feature: Uint8Array;
  level: Uint8Array;
  resource: Uint8Array;
  region: Uint16Array;
  elevation: Uint8Array;
  flags: Uint8Array;
}

export interface MapInfo {
  /** tile 数。 */
  width: number;
  /** tile 数。 */
  height: number;
  /** chunk 列数。 */
  chunksX: number;
  /** chunk 行数。 */
  chunksY: number;
}

export interface TileRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ChunkCoord {
  cx: number;
  cy: number;
}

/** 一次修改的受影响 chunk 记录(含修改前的完整图层数组副本,供 revert)。 */
export interface AffectedChunk {
  cx: number;
  cy: number;
  /** 修改前该 chunk 对应图层数组的完整副本(terrain 系为 Uint8Array,region 为 Uint16Array)。 */
  oldData: Uint8Array | Uint16Array;
}

/** wire ChunkData → ChunkTileData;region 按 u16 LE 字节流还原。 */
export function chunkFromWire(wire: ChunkDataWire): ChunkTileData {
  const regionBytes = Uint8Array.from(wire.region);
  return {
    cx: wire.cx,
    cy: wire.cy,
    terrain: Uint8Array.from(wire.terrain),
    feature: Uint8Array.from(wire.feature),
    level: Uint8Array.from(wire.level),
    resource: Uint8Array.from(wire.resource),
    // 小端机器上字节序与 u16 内存布局一致(§11 陷阱 7)。
    region: new Uint16Array(regionBytes.buffer),
    elevation: Uint8Array.from(wire.elevation),
    flags: Uint8Array.from(wire.flags),
  };
}

function chunkKey(cx: number, cy: number): string {
  return `${cx},${cy}`;
}

/** 地图数据容器:全量驻留内存,chunk 键为 "cx,cy"。 */
export class MapDocument {
  readonly info: MapInfo;
  private chunks: Map<string, ChunkTileData>;

  constructor(info: MapInfo, chunks: ChunkTileData[]) {
    this.info = info;
    this.chunks = new Map(chunks.map((c) => [chunkKey(c.cx, c.cy), c]));
  }

  /** 从 Rust wire 数据构造。 */
  static fromWire(info: MapInfoWire, wires: ChunkDataWire[]): MapDocument {
    const mapInfo: MapInfo = {
      width: info.width,
      height: info.height,
      chunksX: info.chunks_x,
      chunksY: info.chunks_y,
    };
    return new MapDocument(mapInfo, wires.map(chunkFromWire));
  }

  /** 获取 chunk 数据。 */
  getChunk(cx: number, cy: number): ChunkTileData | undefined {
    return this.chunks.get(chunkKey(cx, cy));
  }

  /** 遍历全部 chunk(渲染全量初始化用)。 */
  allChunks(): ChunkTileData[] {
    return [...this.chunks.values()];
  }

  /** 获取指定 tile 的 terrain 值;越界抛 RangeError。 */
  getTerrain(x: number, y: number): number {
    this.assertInBounds(x, y);
    const cx = Math.floor(x / CHUNK_SIZE);
    const cy = Math.floor(y / CHUNK_SIZE);
    const chunk = this.chunks.get(chunkKey(cx, cy));
    if (!chunk) {
      throw new Error(`chunk (${cx},${cy}) 未加载`);
    }
    const idx = MapDocument.tileIndex(x - cx * CHUNK_SIZE, y - cy * CHUNK_SIZE);
    return chunk.terrain[idx];
  }

  /** 批量设置矩形区域内所有 tile 的 terrain(M1 API,转发到 setLayerRect)。 */
  setTerrainRect(
    x: number,
    y: number,
    w: number,
    h: number,
    value: number,
  ): AffectedChunk[] {
    return this.setLayerRect("terrain", x, y, w, h, value);
  }

  /**
   * 批量设置矩形区域内指定图层的值,返回受影响 chunk(含修改前副本,M2 §4)。
   * passability 只写 flags bit0(保留其余位);entity 层不可矩形填充。
   */
  setLayerRect(
    layer: Exclude<LayerKind, "entity">,
    x: number,
    y: number,
    w: number,
    h: number,
    value: number,
  ): AffectedChunk[] {
    const rect = this.clipToMap({ x, y, w, h });
    if (rect === null) {
      return [];
    }
    const affected: AffectedChunk[] = [];
    for (const { cx, cy } of this.getAffectedChunks(rect)) {
      const chunk = this.chunks.get(chunkKey(cx, cy));
      if (!chunk) {
        throw new Error(`chunk (${cx},${cy}) 未加载`);
      }
      const arr = this.layerArray(chunk, layer);
      const oldData = arr.slice();
      const lx0 = Math.max(rect.x - cx * CHUNK_SIZE, 0);
      const ly0 = Math.max(rect.y - cy * CHUNK_SIZE, 0);
      const lx1 = Math.min(rect.x + rect.w - cx * CHUNK_SIZE, CHUNK_SIZE);
      const ly1 = Math.min(rect.y + rect.h - cy * CHUNK_SIZE, CHUNK_SIZE);
      if (layer === "passability") {
        const bit = value & 1;
        for (let ly = ly0; ly < ly1; ly++) {
          for (let lx = lx0; lx < lx1; lx++) {
            const idx = ly * CHUNK_SIZE + lx;
            arr[idx] = (arr[idx] & 0xfe) | bit;
          }
        }
      } else {
        for (let ly = ly0; ly < ly1; ly++) {
          const row = ly * CHUNK_SIZE;
          arr.fill(value, row + lx0, row + lx1);
        }
      }
      affected.push({ cx, cy, oldData });
    }
    return affected;
  }

  /** 图层对应的存储数组(passability 映射到 flags)。 */
  layerArray(
    chunk: ChunkTileData,
    layer: Exclude<LayerKind, "entity">,
  ): Uint8Array | Uint16Array {
    switch (layer) {
      case "terrain":
        return chunk.terrain;
      case "elevation":
        return chunk.elevation;
      case "feature":
        return chunk.feature;
      case "resource":
        return chunk.resource;
      case "region":
        return chunk.region;
      case "passability":
        return chunk.flags;
    }
  }

  /** 获取矩形覆盖的 chunk 列表(裁剪到地图范围)。 */
  getAffectedChunks(rect: TileRect): ChunkCoord[] {
    const clipped = this.clipToMap(rect);
    if (clipped === null) {
      return [];
    }
    const cxMin = Math.floor(clipped.x / CHUNK_SIZE);
    const cyMin = Math.floor(clipped.y / CHUNK_SIZE);
    const cxMax = Math.floor((clipped.x + clipped.w - 1) / CHUNK_SIZE);
    const cyMax = Math.floor((clipped.y + clipped.h - 1) / CHUNK_SIZE);
    const result: ChunkCoord[] = [];
    for (let cy = cyMin; cy <= cyMax; cy++) {
      for (let cx = cxMin; cx <= cxMax; cx++) {
        result.push({ cx, cy });
      }
    }
    return result;
  }

  /** chunk 内 tile 索引 idx = ly * 64 + lx(与 map-core 一致)。 */
  static tileIndex(lx: number, ly: number): number {
    return ly * CHUNK_SIZE + lx;
  }

  /** 矩形裁剪到地图边界;完全在外或尺寸非正返回 null。 */
  private clipToMap(rect: TileRect): TileRect | null {
    const x0 = Math.max(rect.x, 0);
    const y0 = Math.max(rect.y, 0);
    const x1 = Math.min(rect.x + rect.w, this.info.width);
    const y1 = Math.min(rect.y + rect.h, this.info.height);
    if (x1 <= x0 || y1 <= y0) {
      return null;
    }
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  }

  private assertInBounds(x: number, y: number): void {
    if (x < 0 || y < 0 || x >= this.info.width || y >= this.info.height) {
      throw new RangeError(`tile 坐标 (${x},${y}) 超出地图边界`);
    }
  }
}