// 小地图(M4-T5;复用 M2 editor MinimapRenderer/Minimap 方案,适配浏览器 Canvas 2D
// 与流式 chunk 数据)。职责:右下角全图概览(已加载 chunk 地形色 + 未加载暗底)、
// 视口指示矩形、点击/拖拽导航。地形重绘由调用方节流(HUD 1Hz 定时驱动)。

import { CHUNK_SIZE, FALLBACK_COLOR, TERRAIN_COLORS, TILE_PX } from "../canvas/ChunkRenderer";
import type { ViewportRect } from "../canvas/ViewportController";
import type { ChunkTileData } from "../wasm/map_core";

/** 小地图最大尺寸(M2 §8.1 固定 200×150,保持 4:3;非 4:3 地图按比例内缩)。 */
export const MINIMAP_MAX_W = 200;
export const MINIMAP_MAX_H = 150;

/** 未加载 chunk 的暗底色(与页面背景同系,弱化为"未加载"提示)。 */
const UNLOADED_COLOR = 0x161b22;

/** 按地图宽高比计算小地图画布尺寸(内缩到 200×150 以内)。 */
export function computeMinimapSize(mapTilesW: number, mapTilesH: number): { w: number; h: number } {
  const scale = Math.min(MINIMAP_MAX_W / Math.max(1, mapTilesW), MINIMAP_MAX_H / Math.max(1, mapTilesH));
  return {
    w: Math.max(1, Math.round(mapTilesW * scale)),
    h: Math.max(1, Math.round(mapTilesH * scale)),
  };
}

/** 小地图地形数据源(ChunkLoader 满足该契约:getChunk 返回驻留 tile 数据)。 */
export interface MinimapTerrainSource {
  getChunk(cx: number, cy: number): ChunkTileData | undefined;
}

/**
 * 全图地形降采样(M2 §8.1):小地图每像素取对应 tile 的地形色,
 * 所在 chunk 未加载时画暗底。纯函数,输出写入 RGBA 缓冲(可在 node 单测)。
 */
export function buildMinimapTerrain(
  source: MinimapTerrainSource,
  mapTiles: { w: number; h: number },
  data: Uint8ClampedArray,
  mmW: number,
  mmH: number,
): void {
  for (let py = 0; py < mmH; py++) {
    const tileY = Math.min(mapTiles.h - 1, Math.floor((py * mapTiles.h) / mmH));
    const cy = Math.floor(tileY / CHUNK_SIZE);
    const ly = tileY - cy * CHUNK_SIZE;
    for (let px = 0; px < mmW; px++) {
      const tileX = Math.min(mapTiles.w - 1, Math.floor((px * mapTiles.w) / mmW));
      const cx = Math.floor(tileX / CHUNK_SIZE);
      const lx = tileX - cx * CHUNK_SIZE;
      const o = (py * mmW + px) * 4;
      const chunk = source.getChunk(cx, cy);
      let color: number;
      if (!chunk) {
        color = UNLOADED_COLOR;
      } else {
        const t = chunk.terrain[ly * CHUNK_SIZE + lx];
        color = TERRAIN_COLORS[t] ?? FALLBACK_COLOR;
      }
      data[o] = (color >> 16) & 0xff;
      data[o + 1] = (color >> 8) & 0xff;
      data[o + 2] = color & 0xff;
      data[o + 3] = 255;
    }
  }
}

export interface MinimapOptions {
  canvas: HTMLCanvasElement;
  /** 地图尺寸(tile)。 */
  mapTiles: { w: number; h: number };
  /** 导航回调(世界像素坐标,接 ViewportController.centerOn)。 */
  onNavigate: (worldX: number, worldY: number) => void;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}

export class Minimap {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private mapTiles: { w: number; h: number };
  private w: number;
  private h: number;
  private worldW: number;
  private worldH: number;
  private onNavigate: (worldX: number, worldY: number) => void;
  private imageData: ImageData;
  private viewportRect: ViewportRect | null = null;
  private dragging = false;
  private destroyed = false;
  /** 上次重绘时的已加载 chunk 数:未变化则跳过重绘。 */
  private lastLoadedCount = -1;

  constructor(opts: MinimapOptions) {
    this.canvas = opts.canvas;
    this.mapTiles = opts.mapTiles;
    this.onNavigate = opts.onNavigate;
    const size = computeMinimapSize(opts.mapTiles.w, opts.mapTiles.h);
    this.w = size.w;
    this.h = size.h;
    this.worldW = opts.mapTiles.w * TILE_PX;
    this.worldH = opts.mapTiles.h * TILE_PX;
    this.canvas.width = this.w;
    this.canvas.height = this.h;
    const ctx = this.canvas.getContext("2d");
    if (!ctx) {
      throw new Error("Minimap: 无法创建 2D 画布上下文");
    }
    this.ctx = ctx;
    this.imageData = ctx.createImageData(this.w, this.h);
    // 初始全部按未加载暗底绘制,chunk 到达后由 refreshTerrain 增量覆盖。
    const empty: MinimapTerrainSource = { getChunk: () => undefined };
    buildMinimapTerrain(empty, this.mapTiles, this.imageData.data, this.w, this.h);
    this.paint();
    this.canvas.addEventListener("pointerdown", this.onPointerDown);
    this.canvas.addEventListener("pointermove", this.onPointerMove);
    this.canvas.addEventListener("pointerup", this.onPointerUp);
    this.canvas.addEventListener("pointercancel", this.onPointerUp);
    this.canvas.addEventListener("contextmenu", this.onContextMenu);
  }

  /** 依据已加载 chunk 重建地形底图;loadedCount 未变化时跳过(节流由 HUD 定时驱动)。 */
  refreshTerrain(source: MinimapTerrainSource, loadedCount: number): void {
    if (this.destroyed || loadedCount === this.lastLoadedCount) {
      return;
    }
    this.lastLoadedCount = loadedCount;
    buildMinimapTerrain(source, this.mapTiles, this.imageData.data, this.w, this.h);
    this.paint();
  }

  /** 更新视口指示矩形(世界像素);null 清除。 */
  setViewport(rect: ViewportRect | null): void {
    if (this.destroyed) {
      return;
    }
    this.viewportRect = rect;
    this.paint();
  }

  destroy(): void {
    if (this.destroyed) {
      return;
    }
    this.destroyed = true;
    this.canvas.removeEventListener("pointerdown", this.onPointerDown);
    this.canvas.removeEventListener("pointermove", this.onPointerMove);
    this.canvas.removeEventListener("pointerup", this.onPointerUp);
    this.canvas.removeEventListener("pointercancel", this.onPointerUp);
    this.canvas.removeEventListener("contextmenu", this.onContextMenu);
  }

  /** 合成绘制:地形底图 + 视口指示矩形(M2 §8.2 样式)。 */
  private paint(): void {
    this.ctx.putImageData(this.imageData, 0, 0);
    const r = this.viewportRect;
    if (!r) {
      return;
    }
    // 与地图边界求交(视口越界时只画相交部分)。
    const x0 = clamp(r.x, 0, this.worldW);
    const x1 = clamp(r.x + r.w, 0, this.worldW);
    const y0 = clamp(r.y, 0, this.worldH);
    const y1 = clamp(r.y + r.h, 0, this.worldH);
    if (x1 - x0 < 1 || y1 - y0 < 1) {
      return;
    }
    const rx = (x0 / this.worldW) * this.w;
    const ry = (y0 / this.worldH) * this.h;
    const rw = ((x1 - x0) / this.worldW) * this.w;
    const rh = ((y1 - y0) / this.worldH) * this.h;
    this.ctx.fillStyle = "rgba(255, 255, 255, 0.22)";
    this.ctx.strokeStyle = "rgba(255, 255, 255, 0.9)";
    this.ctx.lineWidth = 1;
    this.ctx.fillRect(rx, ry, rw, rh);
    this.ctx.strokeRect(rx, ry, rw, rh);
  }

  /** 小地图事件坐标 → 世界像素 → onNavigate。 */
  private navigateFromEvent(e: PointerEvent): void {
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return;
    }
    const fx = clamp((e.clientX - rect.left) / rect.width, 0, 1);
    const fy = clamp((e.clientY - rect.top) / rect.height, 0, 1);
    this.onNavigate(fx * this.worldW, fy * this.worldH);
  }

  private onPointerDown = (e: PointerEvent): void => {
    this.dragging = true;
    this.canvas.setPointerCapture(e.pointerId);
    this.navigateFromEvent(e);
  };

  private onPointerMove = (e: PointerEvent): void => {
    if (this.dragging) {
      this.navigateFromEvent(e);
    }
  };

  private onPointerUp = (): void => {
    this.dragging = false;
  };

  private onContextMenu = (e: Event): void => {
    e.preventDefault(); // 小地图上不触发右键菜单/行军
  };
}