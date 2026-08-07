// 命令栈与填充命令单元测试(M1 §9.1)。

import { describe, expect, it } from "vitest";
import { CHUNK_SIZE } from "../utils/constants";
import { CommandStack } from "./Command";
import { FillCommand } from "./FillCommand";
import { PlaceEntityCommand, RemoveEntityCommand } from "./EntityCommand";
import { EntityDocument, EntityKind } from "./EntityDocument";
import { MagicWandCommand } from "./MagicWandCommand";
import { RegionBrushCommand } from "./RegionBrushCommand";
import { MapDocument } from "./MapDocument";
import type { ChunkTileData } from "./MapDocument";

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

describe("Command", () => {
  it("fill_command_apply_revert", () => {
    const doc = makeDoc(2, 2);
    // 选区横跨 chunk 0/1 的 x 方向边界。
    const cmd = new FillCommand(
      { x: CHUNK_SIZE - 1, y: CHUNK_SIZE - 2, w: 3, h: 2 },
      "terrain",
      5,
    );
    const affected = cmd.apply(doc);
    expect(affected.map(({ cx, cy }) => [cx, cy])).toEqual([
      [0, 0],
      [1, 0],
    ]);
    expect(doc.getTerrain(CHUNK_SIZE - 1, CHUNK_SIZE - 2)).toBe(5);
    expect(doc.getTerrain(CHUNK_SIZE + 1, CHUNK_SIZE - 1)).toBe(5);
    // 选区外不受影响。
    expect(doc.getTerrain(0, 0)).toBe(0);
    expect(doc.getTerrain(CHUNK_SIZE - 1, CHUNK_SIZE)).toBe(0);
    cmd.revert(doc);
    expect(doc.getTerrain(CHUNK_SIZE - 1, CHUNK_SIZE - 2)).toBe(0);
    expect(doc.getTerrain(CHUNK_SIZE + 1, CHUNK_SIZE - 1)).toBe(0);
  });

  it("fill_command_layer_isolation", () => {
    // M2 T0b:填充只影响指定图层,其他图层不受影响;undo 恢复。
    const doc = makeDoc(2, 2);
    const rect = { x: 1, y: 1, w: 4, h: 4 };
    const cmd = new FillCommand(rect, "feature", 2);
    const affected = cmd.apply(doc);
    expect(affected.length).toBe(1);
    const chunk = doc.getChunk(0, 0);
    expect(chunk).toBeDefined();
    // feature 已写入。
    expect(chunk?.feature[MapDocument.tileIndex(1, 1)]).toBe(2);
    expect(chunk?.feature[MapDocument.tileIndex(4, 4)]).toBe(2);
    // terrain 不受影响。
    expect(doc.getTerrain(1, 1)).toBe(0);
    expect(doc.getTerrain(4, 4)).toBe(0);
    cmd.revert(doc);
    expect(chunk?.feature[MapDocument.tileIndex(1, 1)]).toBe(0);
    expect(chunk?.feature[MapDocument.tileIndex(4, 4)]).toBe(0);
  });

  it("command_stack_undo_redo", () => {
    const doc = makeDoc(2, 2);
    const stack = new CommandStack();
    expect(stack.canUndo()).toBe(false);
    expect(stack.canRedo()).toBe(false);

    stack.execute(new FillCommand({ x: 0, y: 0, w: 2, h: 2 }, "terrain", 3), doc);
    expect(doc.getTerrain(0, 0)).toBe(3);
    expect(doc.getTerrain(1, 1)).toBe(3);
    expect(stack.canUndo()).toBe(true);
    expect(stack.canRedo()).toBe(false);

    // 撤销后数据一致。
    const undoAffected = stack.undo(doc);
    expect(undoAffected).not.toBeNull();
    expect(undoAffected?.map(({ cx, cy }) => [cx, cy])).toEqual([[0, 0]]);
    expect(doc.getTerrain(0, 0)).toBe(0);
    expect(doc.getTerrain(1, 1)).toBe(0);
    expect(stack.canUndo()).toBe(false);
    expect(stack.canRedo()).toBe(true);

    // 重做后数据一致。
    const redoAffected = stack.redo(doc);
    expect(redoAffected).not.toBeNull();
    expect(doc.getTerrain(0, 0)).toBe(3);
    expect(doc.getTerrain(1, 1)).toBe(3);
    expect(stack.canUndo()).toBe(true);
    expect(stack.canRedo()).toBe(false);

    // 新命令清空 redo 分支。
    stack.execute(new FillCommand({ x: 4, y: 4, w: 1, h: 1 }, "terrain", 6), doc);
    expect(stack.canRedo()).toBe(false);

    // 连续撤销回到初始状态,栈空返回 null。
    stack.undo(doc);
    stack.undo(doc);
    expect(doc.getTerrain(4, 4)).toBe(0);
    expect(doc.getTerrain(0, 0)).toBe(0);
    expect(stack.undo(doc)).toBeNull();
  });

  it("command_stack_undo_all_types", () => {
    // M2-T1:fill/区划笔刷/魔棒/实体放置/实体删除均可统一 undo/redo;
    // 连续 10 次 undo 回到初始状态(DoD)。
    const doc = makeDoc(2, 2);
    const entities = new EntityDocument({ width: 128, height: 128 });
    const stack = new CommandStack();
    const chunk = doc.getChunk(0, 0);
    expect(chunk).toBeDefined();
    const terrainBefore = Array.from(chunk!.terrain);
    const regionBefore = Array.from(chunk!.region);
    const idx = (x: number, y: number) => MapDocument.tileIndex(x, y);

    stack.execute(new FillCommand({ x: 0, y: 0, w: 4, h: 4 }, "terrain", 5), doc);
    stack.execute(
      new RegionBrushCommand(
        [
          { cx: 0, cy: 0, tx: 0, ty: 0 },
          { cx: 0, cy: 0, tx: 1, ty: 0 },
        ],
        7,
      ),
      doc,
    );
    stack.execute(
      new MagicWandCommand([{ cx: 0, cy: 0, tx: 8, ty: 8 }], "feature", 2),
      doc,
    );
    const placeAffected = stack.execute(
      new PlaceEntityCommand(
        entities,
        EntityKind.Building,
        "house_small",
        10,
        10,
      ),
      doc,
    );

    expect(chunk!.terrain[idx(0, 0)]).toBe(5);
    expect(chunk!.region[idx(0, 0)]).toBe(7);
    expect(chunk!.feature[idx(8, 8)]).toBe(2);
    expect(entities.getAll()).toHaveLength(1);
    // 实体命令不改变 chunk 纹理(§10 T1)。
    expect(placeAffected).toEqual([]);

    stack.undo(doc); // 实体放置
    expect(entities.getAll()).toHaveLength(0);
    stack.undo(doc); // 魔棒
    expect(chunk!.feature[idx(8, 8)]).toBe(0);
    stack.undo(doc); // 区划笔刷
    expect(chunk!.region[idx(0, 0)]).toBe(0);
    stack.undo(doc); // 矩形填充
    expect(Array.from(chunk!.terrain)).toEqual(terrainBefore);
    expect(Array.from(chunk!.region)).toEqual(regionBefore);
    expect(stack.canUndo()).toBe(false);

    // 依次 redo。
    stack.redo(doc);
    expect(chunk!.terrain[idx(0, 0)]).toBe(5);
    stack.redo(doc);
    expect(chunk!.region[idx(0, 0)]).toBe(7);
    stack.redo(doc);
    expect(chunk!.feature[idx(8, 8)]).toBe(2);
    stack.redo(doc);
    expect(entities.getAll()).toHaveLength(1);
    expect(entities.hitTest(11, 11)).not.toBeNull();
    expect(stack.canRedo()).toBe(false);

    // RemoveEntityCommand 同样可 undo。
    const entityId = entities.getAll()[0].id;
    stack.execute(new RemoveEntityCommand(entities, entityId), doc);
    expect(entities.getAll()).toHaveLength(0);
    stack.undo(doc);
    expect(entities.getAll()).toHaveLength(1);
    expect(entities.get(entityId)?.typeKey).toBe("house_small");

    // DoD:连续 10 次 undo 回到初始状态。
    const beforeTen = Array.from(chunk!.terrain);
    for (let i = 0; i < 10; i++) {
      stack.execute(
        new FillCommand({ x: 40 + i, y: 40, w: 1, h: 1 }, "terrain", 2 + i),
        doc,
      );
    }
    for (let i = 0; i < 10; i++) {
      stack.undo(doc);
    }
    expect(Array.from(chunk!.terrain)).toEqual(beforeTen);
  });
});
