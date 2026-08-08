/**
 * M2-T1: 实体文档（设计文档 §5.4;类型见 EntityTypes.ts §5.1）。
 *
 * 设计文档约束：
 * - 实体 id 为自增字符串（避免引入服务端依赖）;
 * - hitTest 必须按 footprint 覆盖判断（禁令 5）;
 * - canPlace = 与已有实体 footprint 无碰撞 + 完全位于地图范围内;
 * - 实体命令 apply/revert 返回 []（无 chunk 纹理变化,§10 T1）。
 *
 * 工程假设：构造函数可选接收地图边界（MapInfo 的 width/height,tile 数）;
 * 未提供时跳过"地图范围内"检查（便于无地图上下文的单元测试）。
 */
import { ENTITY_REGISTRY } from "./EntityRegistry";
import type { Entity, EntityKind, MapBounds } from "./EntityTypes";

export { EntityKind } from "./EntityTypes";
export type { Entity, EntityTypeDef, Footprint, MapBounds } from "./EntityTypes";

export class EntityDocument {
  private entities = new Map<string, Entity>();
  private nextId = 1;

  constructor(private bounds?: MapBounds) {}

  /** 新增实体,id 自增（e1, e2, ...）。 */
  add(
    kind: EntityKind,
    typeKey: string,
    tileX: number,
    tileY: number,
    props: Record<string, unknown> = {},
  ): Entity {
    const id = `e${this.nextId++}`;
    const entity: Entity = { id, kind, typeKey, tileX, tileY, props: { ...props } };
    this.entities.set(id, entity);
    return entity;
  }

  /**
   * 批量载入（M6 修复 P1-6:地图加载时从 entities.json 水合）。
   * 清空现有实体后按原 id 写入,并把自增计数器抬到 max(eN)+1,
   * 避免后续 add() 与载入 id 冲突。
   */
  hydrate(entities: Entity[]): void {
    this.entities.clear();
    let maxId = 0;
    for (const entity of entities) {
      this.entities.set(entity.id, { ...entity, props: { ...entity.props } });
      const m = /^e(\d+)$/.exec(entity.id);
      if (m) {
        maxId = Math.max(maxId, Number(m[1]));
      }
    }
    if (maxId >= this.nextId) {
      this.nextId = maxId + 1;
    }
  }

  /** 以给定 id 恢复实体（undo/redo 复用,不占用自增计数）。 */
  restore(entity: Entity): void {
    this.entities.set(entity.id, { ...entity, props: { ...entity.props } });
  }

  remove(id: string): boolean {
    return this.entities.delete(id);
  }

  update(
    id: string,
    patch: Partial<Pick<Entity, "kind" | "typeKey" | "tileX" | "tileY">> & {
      props?: Record<string, unknown>;
    },
  ): Entity | null {
    const existing = this.entities.get(id);
    if (!existing) {
      return null;
    }
    const updated: Entity = {
      ...existing,
      ...patch,
      props: patch.props ? { ...existing.props, ...patch.props } : existing.props,
    };
    this.entities.set(id, updated);
    return updated;
  }

  get(id: string): Entity | null {
    return this.entities.get(id) ?? null;
  }

  getAll(): Entity[] {
    return [...this.entities.values()];
  }

  /** 反向遍历（后放置者优先）;按 footprint 覆盖判断（禁令 5）。 */
  hitTest(tileX: number, tileY: number): Entity | null {
    const all = this.getAll();
    for (let i = all.length - 1; i >= 0; i--) {
      const entity = all[i];
      const def = ENTITY_REGISTRY[entity.typeKey];
      if (!def) {
        continue;
      }
      const fp = def.footprint;
      const x0 = entity.tileX + fp.offsetX;
      const y0 = entity.tileY + fp.offsetY;
      if (tileX >= x0 && tileX < x0 + fp.w && tileY >= y0 && tileY < y0 + fp.h) {
        return entity;
      }
    }
    return null;
  }

  /** 可放置 = 与已有实体 footprint 无碰撞 + 完全位于地图范围内。 */
  canPlace(kind: EntityKind, typeKey: string, tileX: number, tileY: number): boolean {
    const def = ENTITY_REGISTRY[typeKey];
    if (!def || def.kind !== kind) {
      return false;
    }
    const fp = def.footprint;
    const x0 = tileX + fp.offsetX;
    const y0 = tileY + fp.offsetY;
    if (
      this.bounds &&
      (x0 < 0 || y0 < 0 || x0 + fp.w > this.bounds.width || y0 + fp.h > this.bounds.height)
    ) {
      return false;
    }
    for (const existing of this.entities.values()) {
      const existingDef = ENTITY_REGISTRY[existing.typeKey];
      if (!existingDef) {
        continue;
      }
      const ofp = existingDef.footprint;
      const ox0 = existing.tileX + ofp.offsetX;
      const oy0 = existing.tileY + ofp.offsetY;
      if (x0 < ox0 + ofp.w && ox0 < x0 + fp.w && y0 < oy0 + ofp.h && oy0 < y0 + fp.h) {
        return false;
      }
    }
    return true;
  }
}