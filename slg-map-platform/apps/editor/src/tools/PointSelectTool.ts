// 点选工具(M2-T6):点击 tile 选中实体;无实体命中时读取该 tile 图层值。

import type { EntityDocument } from "../document/EntityDocument";
import type { LayerKind } from "../document/LayerManager";
import { MapDocument } from "../document/MapDocument";
import { CHUNK_SIZE } from "../utils/constants";

/** 点选(M2-T6):实体选择与 tile 值读取。 */
export class PointSelectTool {
  /** 返回覆盖 tile 的实体 id;无则 null。 */
  pick(
    entities: EntityDocument | null,
    tileX: number,
    tileY: number,
  ): string | null {
    if (!entities) {
      return null;
    }
    return entities.hitTest(tileX, tileY)?.id ?? null;
  }

  /** 读取 tile 处图层值;越界/entity 层/chunk 缺失返回 null。 */
  static tileValue(
    doc: MapDocument,
    layer: LayerKind,
    x: number,
    y: number,
  ): number | null {
    if (layer === "entity") {
      return null;
    }
    if (x < 0 || y < 0 || x >= doc.info.width || y >= doc.info.height) {
      return null;
    }
    const cx = Math.floor(x / CHUNK_SIZE);
    const cy = Math.floor(y / CHUNK_SIZE);
    const chunk = doc.getChunk(cx, cy);
    if (!chunk) {
      return null;
    }
    const arr = doc.layerArray(chunk, layer);
    const idx = MapDocument.tileIndex(x - cx * CHUNK_SIZE, y - cy * CHUNK_SIZE);
    const value = arr[idx];
    return layer === "passability" ? value & 1 : value;
  }
}
