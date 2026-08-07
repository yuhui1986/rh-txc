// MagicWandTool 单元测试（M2 §9.1 强制测试名）。

import { describe, expect, it } from "vitest";
import { MapDocument } from "../document/MapDocument";
import type { ChunkTileData } from "../document/MapDocument";
import { CHUNK_SIZE } from "../utils/constants";
import { MagicWandTool } from "./MagicWandTool";

/** 构造 chunksX * chunksY 全零 chunk 的小地图。 */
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

describe("MagicWandTool", () => {
  it("magic_wand_exact_match", () => {
    const doc = makeDoc(2, 2); // 128×128 全 0
    doc.setLayerRect("terrain", 32, 32, 64, 64, 5); // 值 5 区域横跨 4 个 chunk

    const tool = new MagicWandTool(0, 4);
    // 同值区域被选中,且跨 chunk 扩散不中断。
    const hit = tool.onMouseDown({ x: 40, y: 40 }, doc, "terrain");
    expect(hit.tiles).toHaveLength(64 * 64);
    const chunkKeys = new Set(hit.tiles.map((t) => `${t.cx},${t.cy}`));
    expect(chunkKeys.size).toBe(4);
    for (const t of hit.tiles) {
      const gx = t.cx * CHUNK_SIZE + t.tx;
      const gy = t.cy * CHUNK_SIZE + t.ty;
      expect(gx).toBeGreaterThanOrEqual(32);
      expect(gx).toBeLessThan(96);
      expect(gy).toBeGreaterThanOrEqual(32);
      expect(gy).toBeLessThan(96);
    }

    // 异值区域不被选中:从 0 值区域出发只选中 0 的连通区域。
    const outside = tool.onMouseDown({ x: 5, y: 5 }, doc, "terrain");
    expect(outside.tiles).toHaveLength(128 * 128 - 64 * 64);
  });

  it("magic_wand_tolerance", () => {
    const doc = makeDoc(2, 2);
    doc.setLayerRect("terrain", 0, 0, 10, 10, 5);
    doc.setLayerRect("terrain", 10, 0, 10, 10, 6);
    doc.setLayerRect("terrain", 20, 0, 10, 10, 7);

    // 容差 0:只选同值。
    const exact = new MagicWandTool(0, 4).onMouseDown({ x: 0, y: 0 }, doc, "terrain");
    expect(exact.tiles).toHaveLength(100);
    // 容差 1:5 与 6 被选中(|6-5|<=1),7 不被选中(|7-5|>1)。
    const tol1 = new MagicWandTool(1, 4).onMouseDown({ x: 0, y: 0 }, doc, "terrain");
    expect(tol1.tiles).toHaveLength(200);
    // 容差 2:5/6/7 全部被选中。
    const tol2 = new MagicWandTool(2, 4).onMouseDown({ x: 0, y: 0 }, doc, "terrain");
    expect(tol2.tiles).toHaveLength(300);
  });

  it("magic_wand_connectivity", () => {
    const doc = makeDoc(1, 1);
    doc.setLayerRect("terrain", 0, 0, 1, 1, 9);
    doc.setLayerRect("terrain", 1, 1, 1, 1, 9); // 对角同值

    // 4 邻域:对角不连通。
    const four = new MagicWandTool(0, 4).onMouseDown({ x: 0, y: 0 }, doc, "terrain");
    expect(four.tiles).toHaveLength(1);
    // 8 邻域:对角连通。
    const eight = new MagicWandTool(0, 8).onMouseDown({ x: 0, y: 0 }, doc, "terrain");
    expect(eight.tiles).toHaveLength(2);
  });
});