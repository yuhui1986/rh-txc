// 网格覆盖(M1 §6.1/§10-T4):tile 线(浅色)+ chunk 线(深色加粗),
// tile 线密度随缩放动态加倍,缩得太远时只保留 chunk 线。

import { Graphics } from "pixi.js";
import type { MapInfo } from "../document/MapDocument";
import { CHUNK_PX, TILE_PX } from "../utils/constants";
import type { ViewportRect } from "./ViewportController";

/** tile 线最小屏幕间距(px),低于此值时网格步长翻倍。 */
const MIN_TILE_LINE_SPACING = 6;
const TILE_LINE_COLOR = 0xffffff;
const CHUNK_LINE_COLOR = 0x000000;

export class GridOverlay {
  readonly layer = new Graphics();

  private info: MapInfo | null = null;
  private enabled = true;

  setMapInfo(info: MapInfo): void {
    this.info = info;
    this.layer.clear();
  }

  setEnabled(enabled: boolean): void {
    this.enabled = enabled;
    this.layer.visible = enabled;
  }

  isEnabled(): boolean {
    return this.enabled;
  }

  /** 视口变化时重绘可见区域内的网格;线宽除以 zoom 保持屏幕宽度恒定。 */
  redraw(viewport: ViewportRect, zoom: number): void {
    const g = this.layer;
    g.clear();
    const info = this.info;
    if (!this.enabled || !info) {
      return;
    }
    const worldW = info.width * TILE_PX;
    const worldH = info.height * TILE_PX;
    const x0 = Math.max(0, viewport.x);
    const y0 = Math.max(0, viewport.y);
    const x1 = Math.min(worldW, viewport.x + viewport.w);
    const y1 = Math.min(worldH, viewport.y + viewport.h);
    if (x1 <= x0 || y1 <= y0) {
      return;
    }

    // tile 线:步长按 2 的幂加倍,保证屏幕间距不低于阈值(动态密度)。
    let stepPx = TILE_PX;
    while (stepPx * zoom < MIN_TILE_LINE_SPACING) {
      stepPx *= 2;
    }
    if (stepPx < CHUNK_PX) {
      for (let x = Math.ceil(x0 / stepPx) * stepPx; x <= x1; x += stepPx) {
        if (x % CHUNK_PX === 0) continue; // chunk 边界单独绘制
        g.moveTo(x, y0).lineTo(x, y1);
      }
      for (let y = Math.ceil(y0 / stepPx) * stepPx; y <= y1; y += stepPx) {
        if (y % CHUNK_PX === 0) continue;
        g.moveTo(x0, y).lineTo(x1, y);
      }
      g.stroke({ width: 1 / zoom, color: TILE_LINE_COLOR, alpha: 0.15 });
    }

    // chunk 线始终绘制且更粗。
    for (let x = Math.ceil(x0 / CHUNK_PX) * CHUNK_PX; x <= x1; x += CHUNK_PX) {
      g.moveTo(x, y0).lineTo(x, y1);
    }
    for (let y = Math.ceil(y0 / CHUNK_PX) * CHUNK_PX; y <= y1; y += CHUNK_PX) {
      g.moveTo(x0, y).lineTo(x1, y);
    }
    g.stroke({ width: 2 / zoom, color: CHUNK_LINE_COLOR, alpha: 0.5 });
  }

  destroy(): void {
    this.layer.destroy();
  }
}
