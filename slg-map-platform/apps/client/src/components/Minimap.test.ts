// 小地图纯逻辑单测(T5;DOM 部分经类封装,此处仅测降采样与尺寸计算)。
import { describe, expect, it } from "vitest";
import { buildMinimapTerrain, computeMinimapSize } from "./Minimap";
import type { MinimapTerrainSource } from "./Minimap";
import { CHUNK_SIZE } from "../canvas/ChunkRenderer";
import type { ChunkTileData } from "../wasm/map_core";

/** 构造仅含 terrain 的最小 ChunkTileData(fake)。 */
function fakeChunk(cx: number, cy: number, terrainId: number): ChunkTileData {
  return {
    cx,
    cy,
    terrain: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE).fill(terrainId),
  } as unknown as ChunkTileData;
}

function sourceOf(chunks: ChunkTileData[]): MinimapTerrainSource {
  const map = new Map<string, ChunkTileData>();
  for (const c of chunks) {
    map.set(`${c.cx},${c.cy}`, c);
  }
  return { getChunk: (cx, cy) => map.get(`${cx},${cy}`) };
}

function px(data: Uint8ClampedArray, mmW: number, x: number, y: number): [number, number, number, number] {
  const o = (y * mmW + x) * 4;
  return [data[o], data[o + 1], data[o + 2], data[o + 3]];
}

describe("computeMinimapSize", () => {
  it("2048×1536(4:3)→ 恰好 200×150", () => {
    expect(computeMinimapSize(2048, 1536)).toEqual({ w: 200, h: 150 });
  });

  it("非 4:3 地图按比例内缩", () => {
    expect(computeMinimapSize(1000, 1000)).toEqual({ w: 150, h: 150 });
    expect(computeMinimapSize(400, 150)).toEqual({ w: 200, h: 75 });
  });
});

describe("buildMinimapTerrain", () => {
  const mapTiles = { w: CHUNK_SIZE * 2, h: CHUNK_SIZE * 2 }; // 2×2 chunk = 128×128 tile
  const mmW = 100;
  const mmH = 100;

  it("已加载 chunk 按地形色采样,未加载 chunk 画暗底", () => {
    // chunk(0,0)=森林 0x228b22;chunk(1,1)=海 0x000080;(1,0)/(0,1) 未加载
    const src = sourceOf([fakeChunk(0, 0, 1), fakeChunk(1, 1, 5)]);
    const data = new Uint8ClampedArray(mmW * mmH * 4);
    buildMinimapTerrain(src, mapTiles, data, mmW, mmH);
    // 左上(0,0) → tile(0,0) → chunk(0,0) 森林
    expect(px(data, mmW, 0, 0)).toEqual([0x22, 0x8b, 0x22, 255]);
    // 右下(99,99) → tile(126,126) → chunk(1,1) 海
    expect(px(data, mmW, 99, 99)).toEqual([0x00, 0x00, 0x80, 255]);
    // 右上(99,0) → chunk(1,0) 未加载 → 暗底 0x161b22
    expect(px(data, mmW, 99, 0)).toEqual([0x16, 0x1b, 0x22, 255]);
    // 左下(0,99) → chunk(0,1) 未加载 → 暗底
    expect(px(data, mmW, 0, 99)).toEqual([0x16, 0x1b, 0x22, 255]);
  });

  it("未知地形 id 用品红醒目色", () => {
    const src = sourceOf([fakeChunk(0, 0, 42), fakeChunk(1, 0, 42), fakeChunk(0, 1, 42), fakeChunk(1, 1, 42)]);
    const data = new Uint8ClampedArray(mmW * mmH * 4);
    buildMinimapTerrain(src, mapTiles, data, mmW, mmH);
    expect(px(data, mmW, 50, 50)).toEqual([0xff, 0x00, 0xff, 255]);
  });

  it("降采样坐标映射:小地图左右缘分别取到地图最左/最右 chunk", () => {
    const src = sourceOf([fakeChunk(0, 0, 4), fakeChunk(0, 1, 4), fakeChunk(1, 0, 0), fakeChunk(1, 1, 0)]);
    const data = new Uint8ClampedArray(mmW * mmH * 4);
    buildMinimapTerrain(src, mapTiles, data, mmW, mmH);
    // 右缘 px=99 → tileX=126 → chunk(1,*) 平原 0x90ee90
    expect(px(data, mmW, 99, 50)).toEqual([0x90, 0xee, 0x90, 255]);
    // 左缘 px=0 → tileX=0 → chunk(0,*) 湖 0x1e90ff
    expect(px(data, mmW, 0, 50)).toEqual([0x1e, 0x90, 0xff, 255]);
  });
});