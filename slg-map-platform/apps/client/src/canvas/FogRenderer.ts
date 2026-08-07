// 迷雾渲染(M4-T4,§6.3)。
//
// §6.3 原始草图是"覆盖全视口的 Graphics,按 tile 画黑色/半透明矩形"。2048×1536
// 的地图有 314 万 tile,按 tile 画矩形(尤其 fitMap 全图缩小时)无法成立,因此
// 这里改用等价的纹理方案:每个迷雾格(2×2 tile)1 像素写入离屏 canvas,作为
// Sprite 拉伸到全图,线性过滤天然给出柔和边缘。Hidden=不透明黑、Explored=
// α0.6 黑、Visible=透明,与 §6.3 语义一致;脏区增量写像素,仅在玩家移动时
// 重上传纹理(§10.5)。
import { Container, Sprite, Texture } from "pixi.js";
import { TILE_PX } from "./ChunkRenderer";
import { FogOfWar, FogState } from "../game/FogOfWar";
import type { FogDirtyRect } from "../game/FogOfWar";

/** 迷雾聚合格:2×2 tile → 1 纹理像素(纹理与上传体积缩小到 1/4)。 */
export const FOG_CELL = 2;
/** Explored 遮罩不透明度(§6.3:α=0.6)。 */
const ALPHA_EXPLORED = Math.round(255 * 0.6);

export class FogRenderer {
  readonly layer: Container;
  private fog: FogOfWar;
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private imageData: ImageData;
  private texture: Texture;
  private sprite: Sprite;
  private cellsX: number;
  private cellsY: number;
  private destroyed = false;
  /** 已上传纹理的 alpha 镜像:迷雾格状态未变时跳过重上传(M4 性能修复)。 */
  private uploadedAlpha: Uint8Array;

  constructor(fog: FogOfWar) {
    this.fog = fog;
    this.cellsX = Math.max(1, Math.ceil(fog.width / FOG_CELL));
    this.cellsY = Math.max(1, Math.ceil(fog.height / FOG_CELL));
    this.canvas = document.createElement("canvas");
    this.canvas.width = this.cellsX;
    this.canvas.height = this.cellsY;
    const ctx = this.canvas.getContext("2d");
    if (!ctx) {
      throw new Error("FogRenderer: 无法创建 2D 画布上下文");
    }
    this.ctx = ctx;
    this.imageData = ctx.createImageData(this.cellsX, this.cellsY);
    // 初始全图 Hidden(§9-T4):整块填不透明黑(RGB 恒 0,只写 alpha)。
    const init = this.imageData.data;
    for (let o = 3; o < init.length; o += 4) {
      init[o] = 255;
    }
    this.uploadedAlpha = new Uint8Array(this.cellsX * this.cellsY).fill(255);
    ctx.putImageData(this.imageData, 0, 0);
    this.texture = Texture.from(this.canvas);
    this.texture.source.scaleMode = "linear"; // 拉伸时柔化迷雾边缘
    this.sprite = new Sprite(this.texture);
    this.sprite.width = fog.width * TILE_PX;
    this.sprite.height = fog.height * TILE_PX;
    this.layer = new Container();
    this.layer.addChild(this.sprite);
  }

  /** 按迷雾脏区(闭区间 tile 坐标;null=全图)增量重写像素并重上传纹理。 */
  applyDirty(rect: FogDirtyRect | null): void {
    if (this.destroyed) {
      return;
    }
    const c0x = rect ? Math.max(0, Math.floor(rect.minX / FOG_CELL)) : 0;
    const c0y = rect ? Math.max(0, Math.floor(rect.minY / FOG_CELL)) : 0;
    const c1x = rect ? Math.min(this.cellsX - 1, Math.floor(rect.maxX / FOG_CELL)) : this.cellsX - 1;
    const c1y = rect ? Math.min(this.cellsY - 1, Math.floor(rect.maxY / FOG_CELL)) : this.cellsY - 1;
    if (c0x > c1x || c0y > c1y) {
      return;
    }
    const changed = this.fillCells(c0x, c0y, c1x, c1y);
    if (!changed) {
      return; // 迷雾格状态未变:跳过画布写入与纹理重上传(M4 性能修复)
    }
    // 脏子区上传(M4 性能修复):只写变化的矩形区域,替代全画布 putImageData。
    this.ctx.putImageData(this.imageData, 0, 0, c0x, c0y, c1x - c0x + 1, c1y - c0y + 1);
    this.texture.source.update(); // 标记脏,渲染器下一帧重上传
  }

  destroy(): void {
    if (this.destroyed) {
      return;
    }
    this.destroyed = true;
    this.sprite.destroy();
    this.texture.destroy(true);
    this.layer.destroy({ children: true });
  }

  /**
   * 把格区域按当前迷雾状态写入 ImageData alpha 通道
   * (Hidden 不透明黑/Explored 半透明黑/Visible 透明;RGB 恒 0)。
   * 返回是否有格子状态发生变化(M4 性能修复:未变化则无需重上传)。
   */
  private fillCells(c0x: number, c0y: number, c1x: number, c1y: number): boolean {
    const data = this.imageData.data;
    const w = this.cellsX;
    let changed = false;
    for (let cy = c0y; cy <= c1y; cy++) {
      for (let cx = c0x; cx <= c1x; cx++) {
        const state = this.cellState(cx, cy);
        const alpha = state === FogState.Visible ? 0 : state === FogState.Explored ? ALPHA_EXPLORED : 255;
        const ci = cy * w + cx;
        if (this.uploadedAlpha[ci] !== alpha) {
          this.uploadedAlpha[ci] = alpha;
          data[ci * 4 + 3] = alpha;
          changed = true;
        }
      }
    }
    return changed;
  }

  /** 聚合格状态:任一 tile Visible → Visible;否则任一 Explored → Explored;否则 Hidden。 */
  private cellState(cx: number, cy: number): FogState {
    const x0 = cx * FOG_CELL;
    const y0 = cy * FOG_CELL;
    let explored = false;
    for (let dy = 0; dy < FOG_CELL; dy++) {
      for (let dx = 0; dx < FOG_CELL; dx++) {
        const s = this.fog.getState(x0 + dx, y0 + dy);
        if (s === FogState.Visible) {
          return FogState.Visible;
        }
        if (s === FogState.Explored) {
          explored = true;
        }
      }
    }
    return explored ? FogState.Explored : FogState.Hidden;
  }
}