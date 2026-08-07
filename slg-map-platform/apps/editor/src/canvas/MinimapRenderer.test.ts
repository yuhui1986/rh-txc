// MinimapRenderer 单元测试(M2 §9.1:minimap_dimensions)。

import { describe, expect, it } from "vitest";
import { CHUNK_SIZE } from "../utils/constants";
import { MapDocument } from "../document/MapDocument";
import type { ChunkTileData } from "../document/MapDocument";
import {
  MINIMAP_HEIGHT,
  MINIMAP_WIDTH,
  renderMinimap,
} from "./MinimapRenderer";
import type { MinimapImageData, MinimapSurface } from "./MinimapRenderer";

function makeDoc(chunksX: number, chunksY: number): MapDocument {
  const chunks: ChunkTileData[] = [];
  for (let cy = 0; cy < chunksY; cy++) {
    for (let cx = 0; cx < chunksX; cx++) {
      chunks.push({
        cx,
        cy,
        terrain: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        feature: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        level: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        resource: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        region: new Uint16Array(CHUNK_SIZE * CHUNK_SIZE),
        elevation: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        flags: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
      });
    }
  }
  return new MapDocument(
    {
      width: chunksX * CHUNK_SIZE,
      height: chunksY * CHUNK_SIZE,
      chunksX,
      chunksY,
    },
    chunks,
  );
}

/** 无 DOM stub:捕获 createImageData/putImageData。 */
function makeStubSurface() {
  const puts: MinimapImageData[] = [];
  const surface: MinimapSurface = {
    width: 0,
    height: 0,
    getContext: () => ({
      createImageData: (w, h) => ({
        width: w,
        height: h,
        data: new Uint8ClampedArray(w * h * 4),
      }),
      putImageData: (img) => {
        puts.push(img);
      },
    }),
  };
  return { surface, puts };
}

describe("MinimapRenderer", () => {
  it("minimap_dimensions", () => {
    const doc = makeDoc(2, 2);
    // 左上角 = 森林(0x228b22)。
    doc.setTerrainRect(0, 0, 1, 1, 1);
    const { surface, puts } = makeStubSurface();
    const out = renderMinimap(doc, (w, h) => {
      surface.width = w;
      surface.height = h;
      return surface;
    });
    expect(out.width).toBe(MINIMAP_WIDTH);
    expect(out.height).toBe(MINIMAP_HEIGHT);
    expect(MINIMAP_WIDTH).toBe(200);
    expect(MINIMAP_HEIGHT).toBe(150);
    expect(puts).toHaveLength(1);
    const data = puts[0].data;
    expect(data.length).toBe(200 * 150 * 4);
    // 全部像素 alpha=255。
    for (let i = 3; i < data.length; i += 4) {
      expect(data[i]).toBe(255);
    }
    // 左上角像素 = 森林色。
    expect(data[0]).toBe(0x22);
    expect(data[1]).toBe(0x8b);
    expect(data[2]).toBe(0x22);
  });
});
