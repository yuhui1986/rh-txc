// M2-T1: 魔棒填充命令（设计文档 §7.3 + §10 T1）。
// 对任意 tile 集合（可跨 chunk）应用新值;oldData 按受影响 chunk 一次性快照。

import type { Command } from "./Command";
import type { FillableLayer } from "./FillCommand";
import { MapDocument } from "./MapDocument";
import type { AffectedChunk } from "./MapDocument";

/** 魔棒/区划笔刷的选区 tile:cx/cy = chunk 号,tx/ty = chunk 内坐标（0..63）。 */
export interface TileRef {
  cx: number;
  cy: number;
  tx: number;
  ty: number;
}

export class MagicWandCommand implements Command {
  readonly name = "magic_wand";
  private affected: AffectedChunk[] = [];

  constructor(
    private readonly tiles: TileRef[],
    /** 填充目标图层（执行时的活跃图层,undo/redo 时保持不变）。 */
    private readonly layer: FillableLayer,
    private readonly newValue: number,
  ) {}

  apply(doc: MapDocument): AffectedChunk[] {
    // 按受影响 chunk 一次性快照（含跨 chunk 选区）。
    const chunkKeys = new Set<string>();
    for (const tile of this.tiles) {
      chunkKeys.add(`${tile.cx},${tile.cy}`);
    }
    const affected: AffectedChunk[] = [];
    for (const key of chunkKeys) {
      const [cx, cy] = key.split(",").map(Number);
      const chunk = doc.getChunk(cx, cy);
      if (!chunk) {
        throw new Error(`chunk (${cx},${cy}) 未加载`);
      }
      affected.push({ cx, cy, oldData: doc.layerArray(chunk, this.layer).slice() });
    }
    // 逐 tile 写入;passability 只写 flags bit0（与 setLayerRect 语义一致）。
    for (const tile of this.tiles) {
      const chunk = doc.getChunk(tile.cx, tile.cy);
      if (!chunk) {
        continue;
      }
      const arr = doc.layerArray(chunk, this.layer);
      const idx = MapDocument.tileIndex(tile.tx, tile.ty);
      if (this.layer === "passability") {
        arr[idx] = (arr[idx] & 0xfe) | (this.newValue & 1);
      } else if (this.layer === "region") {
        arr[idx] = this.newValue & 0xffff;
      } else {
        arr[idx] = this.newValue & 0xff;
      }
    }
    this.affected = affected;
    return affected;
  }

  revert(doc: MapDocument): void {
    for (const { cx, cy, oldData } of this.affected) {
      const chunk = doc.getChunk(cx, cy);
      if (chunk) {
        doc.layerArray(chunk, this.layer).set(oldData);
      }
    }
    this.affected = [];
  }
}