// 选区覆盖（M1 §6.1/§8.3 矩形拖拽;M2-T2 扩展:魔棒模式 + 已确认选区高亮）。
// - rect 模式:左键拖拽起点→终点,虚线框高亮;确认后 onSelectionEnd(rect, additive)。
// - wand 模式:点击触发 onWandClick(tile, additive)（BFS 由上层 MagicWandTool 完成）。
// - setHighlightTiles:已确认选区统一按 tile 高亮渲染（矩形/魔棒通用,
//   替代设计文档中"矩形虚线框/魔棒轮廓描边"的差异化样式——工程假设:
//   tile 高亮对两种选区都更直观,且实现单一可靠）。

import { Graphics } from "pixi.js";
import type { MapInfo, TileRect } from "../document/MapDocument";
import type { TileRef } from "../document/MagicWandCommand";
import { CHUNK_SIZE, TILE_PX } from "../utils/constants";
import { screenToTile } from "./ViewportController";
import type { TileCoord, ViewportController } from "./ViewportController";

/** 虚线段长与间隔（世界 px）。 */
const DASH_PX = 12;
const GAP_PX = 8;

export type SelectionToolMode = "rect" | "wand" | "select" | "entity" | "region" | "height" | "spray";

export class SelectionOverlay {
  readonly layer = new Graphics();

  private info: MapInfo | null = null;
  private rect: TileRect | null = null;
  private anchor: TileCoord | null = null;
  private dragging = false;
  private zoom = 1;
  private host: HTMLElement | null = null;
  private controller: ViewportController | null = null;
  private mode: SelectionToolMode = "rect";
  private wandTile: TileCoord | null = null;
  /** 已确认的选区 tile 集合（矩形/魔棒统一）。 */
  private highlight: TileRef[] | null = null;
  private onSelectionEnd: ((rect: TileRect, additive: boolean) => void) | null =
    null;
  private onWandClick: ((tile: TileCoord, additive: boolean) => void) | null =
    null;
  /** M2-T3:entity 模式点击分发(放置/选中逻辑在上层)。 */
  private onTileClick: ((tile: TileCoord) => void) | null = null;
  /** M2-T4:region 模式笔刷回调。 */
  private brushing = false;
  private onBrushTile: ((tile: TileCoord) => void) | null = null;
  private onBrushEnd: (() => void) | null = null;

  setMapInfo(info: MapInfo): void {
    this.info = info;
    this.clearAll();
  }

  setMode(mode: SelectionToolMode): void {
    this.mode = mode;
  }

  setOnSelectionEnd(
    cb: ((rect: TileRect, additive: boolean) => void) | null,
  ): void {
    this.onSelectionEnd = cb;
  }

  setOnWandClick(
    cb: ((tile: TileCoord, additive: boolean) => void) | null,
  ): void {
    this.onWandClick = cb;
  }

  setOnTileClick(cb: ((tile: TileCoord) => void) | null): void {
    this.onTileClick = cb;
  }

  setOnBrushTile(cb: ((tile: TileCoord) => void) | null): void {
    this.onBrushTile = cb;
  }

  setOnBrushEnd(cb: (() => void) | null): void {
    this.onBrushEnd = cb;
  }

  getRect(): TileRect | null {
    return this.rect ? { ...this.rect } : null;
  }

  /** 清除拖拽中的矩形（保留已确认选区高亮）。 */
  clear(): void {
    this.rect = null;
    this.anchor = null;
    this.draw();
  }

  /** 清除全部（含已确认选区）。 */
  clearAll(): void {
    this.highlight = null;
    this.clear();
  }

  /** 设置已确认选区（null/空 = 清除）。 */
  setHighlightTiles(tiles: TileRef[] | null): void {
    this.highlight = tiles && tiles.length > 0 ? tiles : null;
    this.draw();
  }

  attach(host: HTMLElement, controller: ViewportController): void {
    this.host = host;
    this.controller = controller;
    host.addEventListener("pointerdown", this.onPointerDown);
    window.addEventListener("pointermove", this.onPointerMove);
    window.addEventListener("pointerup", this.onPointerUp);
  }

  detach(): void {
    this.host?.removeEventListener("pointerdown", this.onPointerDown);
    window.removeEventListener("pointermove", this.onPointerMove);
    window.removeEventListener("pointerup", this.onPointerUp);
    this.host = null;
    this.controller = null;
  }

  /** 视口变化时按当前 zoom 重绘,保持虚线边框屏幕宽度恒定。 */
  redraw(zoom: number): void {
    this.zoom = zoom;
    this.draw();
  }

  /** 事件坐标 → 钳制到地图范围内的 tile 坐标。 */
  private tileAt(e: { clientX: number; clientY: number }): TileCoord | null {
    const host = this.host;
    const controller = this.controller;
    const info = this.info;
    if (!host || !controller || !info) {
      return null;
    }
    const bounds = host.getBoundingClientRect();
    const tile = screenToTile(
      { x: e.clientX - bounds.left, y: e.clientY - bounds.top },
      controller.getState(),
    );
    return {
      x: Math.min(Math.max(tile.x, 0), info.width - 1),
      y: Math.min(Math.max(tile.y, 0), info.height - 1),
    };
  }

  // 空格+左键/中键由 ViewportController 处理平移,这里只在纯左键时选区。
  private onPointerDown = (e: PointerEvent): void => {
    if (e.button !== 0 || this.controller?.isPanning) {
      return;
    }
    const tile = this.tileAt(e);
    if (!tile) {
      return;
    }
    if (this.mode === "region" || this.mode === "height" || this.mode === "spray") {
      // M2-T4:区划笔刷,拖拽连续上报 tile,抬起结束一笔。
      this.brushing = true;
      this.onBrushTile?.(tile);
      e.preventDefault();
      return;
    }
    if (this.mode === "entity" || this.mode === "select") {
      // M2-T3/T6:实体/点选模式不做选区,点击分发给上层。
      this.onTileClick?.(tile);
      e.preventDefault();
      return;
    }
    if (this.mode === "wand") {
      // 魔棒模式:记录点击 tile,抬起时触发选择。
      this.wandTile = tile;
      e.preventDefault();
      return;
    }
    this.dragging = true;
    this.anchor = tile;
    this.rect = { x: tile.x, y: tile.y, w: 1, h: 1 };
    this.draw();
    e.preventDefault();
  };

  private onPointerMove = (e: PointerEvent): void => {
    if (this.mode === "region" || this.mode === "height" || this.mode === "spray") {
      if (!this.brushing) {
        return;
      }
      const tile = this.tileAt(e);
      if (tile) {
        this.onBrushTile?.(tile);
      }
      return;
    }
    if (!this.dragging || !this.anchor) {
      return;
    }
    const tile = this.tileAt(e);
    if (!tile) {
      return;
    }
    this.rect = {
      x: Math.min(this.anchor.x, tile.x),
      y: Math.min(this.anchor.y, tile.y),
      w: Math.abs(tile.x - this.anchor.x) + 1,
      h: Math.abs(tile.y - this.anchor.y) + 1,
    };
    this.draw();
  };

  private onPointerUp = (e: PointerEvent): void => {
    if (this.mode === "region" || this.mode === "height" || this.mode === "spray") {
      if (this.brushing) {
        this.brushing = false;
        this.onBrushEnd?.();
      }
      return;
    }
    if (this.mode === "wand") {
      const tile = this.wandTile;
      this.wandTile = null;
      if (tile && this.onWandClick) {
        this.onWandClick(tile, e.shiftKey);
      }
      return;
    }
    if (!this.dragging) {
      return;
    }
    this.dragging = false;
    this.anchor = null;
    if (this.rect && this.onSelectionEnd) {
      this.onSelectionEnd({ ...this.rect }, e.shiftKey);
    }
  };

  private draw(): void {
    const g = this.layer;
    g.clear();
    const rect = this.rect;
    if (rect) {
      const x = rect.x * TILE_PX;
      const y = rect.y * TILE_PX;
      const w = rect.w * TILE_PX;
      const h = rect.h * TILE_PX;
      g.rect(x, y, w, h).fill({ color: 0xffffff, alpha: 0.1 });
      // PixiJS 8 无原生虚线,按段绘制四条边。
      this.dashEdge(g, x, y, x + w, y);
      this.dashEdge(g, x + w, y, x + w, y + h);
      this.dashEdge(g, x + w, y + h, x, y + h);
      this.dashEdge(g, x, y + h, x, y);
      g.stroke({ width: 1.5 / this.zoom, color: 0xffffff, alpha: 0.9 });
    }
    // 已确认选区:逐 tile 半透明高亮。
    const hl = this.highlight;
    if (hl) {
      for (const t of hl) {
        g.rect(
          (t.cx * CHUNK_SIZE + t.tx) * TILE_PX,
          (t.cy * CHUNK_SIZE + t.ty) * TILE_PX,
          TILE_PX,
          TILE_PX,
        );
      }
      g.fill({ color: 0x38bdf8, alpha: 0.3 });
    }
  }

  private dashEdge(
    g: Graphics,
    x0: number,
    y0: number,
    x1: number,
    y1: number,
  ): void {
    const len = Math.hypot(x1 - x0, y1 - y0);
    if (len === 0) {
      return;
    }
    const ux = (x1 - x0) / len;
    const uy = (y1 - y0) / len;
    let d = 0;
    while (d < len) {
      const end = Math.min(d + DASH_PX, len);
      g.moveTo(x0 + ux * d, y0 + uy * d).lineTo(x0 + ux * end, y0 + uy * end);
      d += DASH_PX + GAP_PX;
    }
  }

  destroy(): void {
    this.layer.destroy();
  }
}