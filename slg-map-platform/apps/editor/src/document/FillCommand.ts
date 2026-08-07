// 矩形填充命令(M1 §8.2,M2 T0b 扩展:记录活跃图层,只写该图层)。

import type { Command } from "./Command";
import type { LayerKind } from "./LayerManager";
import type { AffectedChunk, MapDocument, TileRect } from "./MapDocument";

/** 可矩形填充的图层(entity 层无矩形填充)。 */
export type FillableLayer = Exclude<LayerKind, "entity">;

export class FillCommand implements Command {
  readonly name = "fill";

  private affected: AffectedChunk[] = [];

  constructor(
    private readonly rect: TileRect,
    /** 填充目标图层(执行时的活跃图层,undo/redo 时保持不变)。 */
    private readonly layer: FillableLayer,
    private readonly newValue: number,
  ) {}

  apply(doc: MapDocument): AffectedChunk[] {
    this.affected = doc.setLayerRect(
      this.layer,
      this.rect.x,
      this.rect.y,
      this.rect.w,
      this.rect.h,
      this.newValue,
    );
    return this.affected;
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
