// 小地图渲染(M2 §8.1):Canvas 2D 降采样全图 terrain,固定 200×150。
// 测试环境无 DOM:canvas 经工厂参数注入,Node 下用 stub 断言尺寸。

import type { MapDocument } from "../document/MapDocument";
import { terrainColor } from "../utils/terrainColors";

/** 小地图固定尺寸(§8.1,保持 4:3)。 */
export const MINIMAP_WIDTH = 200;
export const MINIMAP_HEIGHT = 150;

export interface MinimapImageData {
  width: number;
  height: number;
  data: Uint8ClampedArray;
}

export interface MinimapContext2D {
  createImageData(w: number, h: number): MinimapImageData;
  putImageData(imageData: MinimapImageData, dx: number, dy: number): void;
}

export interface MinimapSurface {
  width: number;
  height: number;
  getContext(id: "2d"): MinimapContext2D | null;
}

export type MinimapCanvasFactory = (
  width: number,
  height: number,
) => MinimapSurface;

/** 浏览器默认工厂:创建真实 <canvas> 元素。 */
export const createBrowserCanvas: MinimapCanvasFactory = (width, height) => {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas as unknown as MinimapSurface;
};

/**
 * 生成小地图(§8.1):全图 terrain 按像素比例降采样,
 * 颜色与主视图 terrain 映射一致;仅 terrain,region 不参与。
 */
export function renderMinimap(
  doc: MapDocument,
  canvasFactory: MinimapCanvasFactory = createBrowserCanvas,
): MinimapSurface {
  const surface = canvasFactory(MINIMAP_WIDTH, MINIMAP_HEIGHT);
  const ctx = surface.getContext("2d");
  if (!ctx) {
    return surface;
  }
  const { width, height } = doc.info;
  const imageData = ctx.createImageData(MINIMAP_WIDTH, MINIMAP_HEIGHT);
  const data = imageData.data;
  for (let py = 0; py < MINIMAP_HEIGHT; py++) {
    const tileY = Math.min(
      height - 1,
      Math.floor((py * height) / MINIMAP_HEIGHT),
    );
    for (let px = 0; px < MINIMAP_WIDTH; px++) {
      const tileX = Math.min(
        width - 1,
        Math.floor((px * width) / MINIMAP_WIDTH),
      );
      const color = terrainColor(doc.getTerrain(tileX, tileY));
      const i = (py * MINIMAP_WIDTH + px) * 4;
      data[i] = (color >> 16) & 0xff;
      data[i + 1] = (color >> 8) & 0xff;
      data[i + 2] = color & 0xff;
      data[i + 3] = 255;
    }
  }
  ctx.putImageData(imageData, 0, 0);
  return surface;
}
