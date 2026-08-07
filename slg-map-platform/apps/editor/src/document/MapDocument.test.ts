import { describe, expect, it } from "vitest";
import { CHUNK_SIZE } from "../utils/constants";
import { MapDocument } from "./MapDocument";
import type { ChunkTileData } from "./MapDocument";

/** 构造 chunksX × chunksY 全零 chunk 的小地图。 */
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

describe("MapDocument", () => {
  it("map_document_set_terrain_rect", () => {
    const doc = makeDoc(2, 2);
    // 矩形横跨 4 个 chunk 的交界处。
    const affected = doc.setTerrainRect(CHUNK_SIZE - 2, CHUNK_SIZE - 2, 4, 4, 3);
    expect(affected).toHaveLength(4);
    for (let y = CHUNK_SIZE - 2; y < CHUNK_SIZE + 2; y++) {
      for (let x = CHUNK_SIZE - 2; x < CHUNK_SIZE + 2; x++) {
        expect(doc.getTerrain(x, y)).toBe(3);
      }
    }
    // 矩形外仍为 0。
    expect(doc.getTerrain(0, 0)).toBe(0);
    expect(doc.getTerrain(CHUNK_SIZE + 2, CHUNK_SIZE)).toBe(0);
    // 越界部分被裁剪,不报错。
    const clipped = doc.setTerrainRect(-5, -5, 8, 8, 5);
    expect(clipped.length).toBeGreaterThan(0);
    expect(doc.getTerrain(0, 0)).toBe(5);
    // oldData 保存修改前快照。
    const snapshot = doc.setTerrainRect(0, 0, 1, 1, 7);
    expect(snapshot[0].oldData[0]).toBe(5);
  });

  it("map_document_get_chunk", () => {
    const doc = makeDoc(2, 2);
    expect(doc.getChunk(0, 0)).toBeDefined();
    expect(doc.getChunk(1, 1)?.cx).toBe(1);
    expect(doc.getChunk(2, 0)).toBeUndefined();
    expect(doc.getChunk(0, 2)).toBeUndefined();
    expect(() => doc.getTerrain(2 * CHUNK_SIZE, 0)).toThrow(RangeError);
  });
});
