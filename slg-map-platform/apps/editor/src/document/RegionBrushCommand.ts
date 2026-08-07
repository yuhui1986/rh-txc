// M2-T1: 区划笔刷命令（设计文档 §6.4 + §10 T1）。
// 把任意 tile 集合（可跨 chunk）的 region 图层写为指定区划 ID。

import type { Command } from "./Command";
import { MapDocument } from "./MapDocument";
import type { AffectedChunk } from "./MapDocument";
import type { TileRef } from "./MagicWandCommand";

export class RegionBrushCommand implements Command {
  readonly name = "region_brush";
  private affected: AffectedChunk[] = [];
  private readonly regionId: number;

  constructor(private readonly tiles: TileRef[], regionId: number) {
    this.regionId = regionId & 0xffff;
  }

  apply(doc: MapDocument): AffectedChunk[] {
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
      affected.push({ cx, cy, oldData: chunk.region.slice() });
    }
    for (const tile of this.tiles) {
      const chunk = doc.getChunk(tile.cx, tile.cy);
      if (!chunk) {
        continue;
      }
      chunk.region[MapDocument.tileIndex(tile.tx, tile.ty)] = this.regionId;
    }
    this.affected = affected;
    return affected;
  }

  revert(doc: MapDocument): void {
    for (const { cx, cy, oldData } of this.affected) {
      const chunk = doc.getChunk(cx, cy);
      if (chunk) {
        chunk.region.set(oldData);
      }
    }
    this.affected = [];
  }
}