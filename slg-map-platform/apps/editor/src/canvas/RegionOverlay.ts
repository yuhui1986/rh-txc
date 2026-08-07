// 区划边界覆盖(M2 §6.3):每次视口变化实时扫描可见 tile,
// 相邻 tile 的 region_id 不同时绘制 2px 黑色边界线(禁令 6:不缓存)。

import { Graphics } from "pixi.js";
import { MapDocument } from "../document/MapDocument";
import type { TileRect } from "../document/MapDocument";
import { CHUNK_SIZE, TILE_PX } from "../utils/constants";
import type { ViewportRect } from "./ViewportController";

/**
 * 扫描可见 tile,与右/下相邻 tile 的 region_id 不同时绘制边界线段(§6.3)。
 * visibleRect 为 tile 单位(越界部分自动裁剪);按 chunk 批量读取以减少查找。
 */
export function renderRegionBoundaries(
  graphics: Graphics,
  doc: MapDocument,
  visibleRect: TileRect,
  zoom = 1,
): void {
  const x0 = Math.max(0, visibleRect.x);
  const y0 = Math.max(0, visibleRect.y);
  const x1 = Math.min(doc.info.width - 1, visibleRect.x + visibleRect.w - 1);
  const y1 = Math.min(doc.info.height - 1, visibleRect.y + visibleRect.h - 1);
  if (x1 < x0 || y1 < y0) {
    return;
  }

  /** 跨 chunk 边界的邻 tile 回退查找。 */
  const idAt = (x: number, y: number): number => {
    const cx = Math.floor(x / CHUNK_SIZE);
    const cy = Math.floor(y / CHUNK_SIZE);
    const chunk = doc.getChunk(cx, cy);
    if (!chunk) {
      return 0;
    }
    return chunk.region[MapDocument.tileIndex(x - cx * CHUNK_SIZE, y - cy * CHUNK_SIZE)];
  };

  const g = graphics;
  const cxMin = Math.floor(x0 / CHUNK_SIZE);
  const cyMin = Math.floor(y0 / CHUNK_SIZE);
  const cxMax = Math.floor(x1 / CHUNK_SIZE);
  const cyMax = Math.floor(y1 / CHUNK_SIZE);
  for (let cy = cyMin; cy <= cyMax; cy++) {
    for (let cx = cxMin; cx <= cxMax; cx++) {
      const chunk = doc.getChunk(cx, cy);
      if (!chunk) {
        continue;
      }
      const lx0 = Math.max(0, x0 - cx * CHUNK_SIZE);
      const ly0 = Math.max(0, y0 - cy * CHUNK_SIZE);
      const lx1 = Math.min(CHUNK_SIZE - 1, x1 - cx * CHUNK_SIZE);
      const ly1 = Math.min(CHUNK_SIZE - 1, y1 - cy * CHUNK_SIZE);
      const baseX = cx * CHUNK_SIZE;
      const baseY = cy * CHUNK_SIZE;
      for (let ly = ly0; ly <= ly1; ly++) {
        for (let lx = lx0; lx <= lx1; lx++) {
          const id = chunk.region[MapDocument.tileIndex(lx, ly)];
          const gx = baseX + lx;
          const gy = baseY + ly;
          // 右邻(同一 chunk 直接读,跨界回退查找)。
          if (gx < x1) {
            const rightId =
              lx < CHUNK_SIZE - 1
                ? chunk.region[MapDocument.tileIndex(lx + 1, ly)]
                : idAt(gx + 1, gy);
            if (rightId !== id) {
              const px = (gx + 1) * TILE_PX;
              g.moveTo(px, gy * TILE_PX).lineTo(px, (gy + 1) * TILE_PX);
            }
          }
          // 下邻。
          if (gy < y1) {
            const downId =
              ly < CHUNK_SIZE - 1
                ? chunk.region[MapDocument.tileIndex(lx, ly + 1)]
                : idAt(gx, gy + 1);
            if (downId !== id) {
              const py = (gy + 1) * TILE_PX;
              g.moveTo(gx * TILE_PX, py).lineTo((gx + 1) * TILE_PX, py);
            }
          }
        }
      }
    }
  }
  g.stroke({ width: 2 / zoom, color: 0x000000, alpha: 0.9 });
}

/** 区划边界 overlay:挂在 viewportContainer,图层之上、网格之下。 */
export class RegionOverlay {
  readonly layer = new Graphics();
  private doc: MapDocument | null = null;

  setDocument(doc: MapDocument | null): void {
    this.doc = doc;
    this.layer.clear();
  }

  /** 跟随 region 图层可见性(§6.3:仅在 region 图层可见时渲染)。 */
  setEnabled(visible: boolean): void {
    this.layer.visible = visible;
  }

  /** 视口变化 → 立即重扫(禁令 6:不缓存)。 */
  redraw(viewport: ViewportRect, zoom: number): void {
    this.layer.clear();
    const doc = this.doc;
    if (!doc || !this.layer.visible) {
      return;
    }
    const rect: TileRect = {
      x: Math.floor(viewport.x / TILE_PX),
      y: Math.floor(viewport.y / TILE_PX),
      w: Math.ceil(viewport.w / TILE_PX) + 1,
      h: Math.ceil(viewport.h / TILE_PX) + 1,
    };
    renderRegionBoundaries(this.layer, doc, rect, zoom);
  }

  destroy(): void {
    this.layer.destroy();
  }
}