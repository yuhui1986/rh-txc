// PointSelectTool 单元测试(M2-T6)。

import { describe, expect, it } from "vitest";
import { EntityDocument, EntityKind } from "../document/EntityDocument";
import { MapDocument } from "../document/MapDocument";
import type { ChunkTileData } from "../document/MapDocument";
import { CHUNK_SIZE } from "../utils/constants";
import { PointSelectTool } from "./PointSelectTool";

function makeDoc(): MapDocument {
  const chunk: ChunkTileData = {
    cx: 0,
    cy: 0,
    terrain: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
    feature: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
    level: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
    resource: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
    region: new Uint16Array(CHUNK_SIZE * CHUNK_SIZE),
    elevation: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
    flags: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
  };
  return new MapDocument(
    { width: CHUNK_SIZE, height: CHUNK_SIZE, chunksX: 1, chunksY: 1 },
    [chunk],
  );
}

describe("PointSelectTool", () => {
  it("point_select_pick_and_tile_value", () => {
    const doc = makeDoc();
    doc.setLayerRect("region", 2, 2, 1, 1, 7);
    const entities = new EntityDocument({ width: CHUNK_SIZE, height: CHUNK_SIZE });
    const entity = entities.add(EntityKind.Building, "house_small", 2, 2);
    const tool = new PointSelectTool();
    // footprint 覆盖内 → 选中实体。
    expect(tool.pick(entities, 2, 2)).toBe(entity.id);
    expect(tool.pick(entities, 3, 3)).toBe(entity.id);
    // 无实体 → null。
    expect(tool.pick(entities, 60, 60)).toBeNull();
    expect(tool.pick(null, 2, 2)).toBeNull();
    // tile 值读取。
    expect(PointSelectTool.tileValue(doc, "region", 2, 2)).toBe(7);
    expect(PointSelectTool.tileValue(doc, "terrain", 0, 0)).toBe(0);
    expect(PointSelectTool.tileValue(doc, "entity", 2, 2)).toBeNull();
    expect(PointSelectTool.tileValue(doc, "terrain", CHUNK_SIZE + 5, 0)).toBeNull();
  });
});
