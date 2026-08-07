// 寻路覆盖层(M4-T3,§7.2):路径折线 + 起终点标记,挂在 pathLayer。
// show() 重建 Graphics;clear()/destroy() 释放。

import { Container, Graphics } from "pixi.js";
import { TILE_PX } from "../canvas/ChunkRenderer";

/** 路径颜色(绿,与实体占位色区分)。 */
const PATH_COLOR = 0x3fb950;

export class PathOverlay {
  private gfx: Graphics | null = null;

  constructor(private readonly layer: Container) {}

  /** 绘制路径(tile 坐标序列,取 tile 中心连线);先清除旧覆盖物。 */
  show(path: Array<[number, number]>): void {
    this.clear();
    if (path.length === 0) {
      return;
    }
    const toPx = (tile: number): number => (tile + 0.5) * TILE_PX;
    const g = new Graphics();
    if (path.length > 1) {
      g.moveTo(toPx(path[0][0]), toPx(path[0][1]));
      for (let i = 1; i < path.length; i++) {
        g.lineTo(toPx(path[i][0]), toPx(path[i][1]));
      }
      g.stroke({ width: 2, color: PATH_COLOR, alpha: 0.9 });
    }
    const [sx, sy] = path[0];
    const [ex, ey] = path[path.length - 1];
    g.circle(toPx(sx), toPx(sy), 3);
    g.fill({ color: PATH_COLOR, alpha: 0.95 });
    g.circle(toPx(ex), toPx(ey), 5);
    g.stroke({ width: 2, color: PATH_COLOR, alpha: 0.95 });
    g.circle(toPx(ex), toPx(ey), 2);
    g.fill({ color: PATH_COLOR, alpha: 0.95 });
    this.layer.addChild(g);
    this.gfx = g;
  }

  /** 清除覆盖物(路径不可达/新命令前调用)。 */
  clear(): void {
    this.gfx?.destroy();
    this.gfx = null;
  }

  destroy(): void {
    this.clear();
  }
}