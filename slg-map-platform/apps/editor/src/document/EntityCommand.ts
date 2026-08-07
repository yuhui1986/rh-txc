// M2-T1: 实体命令（设计文档 §10 T1）。
// apply/revert 一律返回 []（实体不改变 chunk 纹理,无需脏区重绘）。
// 三类命令均通过 EntityDocument.restore 稳定恢复同一实体 id。
// 参数 doc 未使用（实体数据独立于 MapDocument）,故签名省略。

import type { Command } from "./Command";
import type { AffectedChunk } from "./MapDocument";
import type { Entity, EntityDocument, EntityKind } from "./EntityDocument";

export class PlaceEntityCommand implements Command {
  readonly name = "place_entity";
  private placed: Entity | null = null;

  constructor(
    private readonly entities: EntityDocument,
    private readonly kind: EntityKind,
    private readonly typeKey: string,
    private readonly tileX: number,
    private readonly tileY: number,
    private readonly props: Record<string, unknown> = {},
  ) {}

  apply(): AffectedChunk[] {
    if (this.placed) {
      // redo:恢复同一实体（同 id）。
      this.entities.restore(this.placed);
    } else {
      this.placed = this.entities.add(this.kind, this.typeKey, this.tileX, this.tileY, this.props);
    }
    return [];
  }

  revert(): void {
    if (this.placed) {
      this.entities.remove(this.placed.id);
    }
  }
}

export class RemoveEntityCommand implements Command {
  readonly name = "remove_entity";
  private snapshot: Entity | null = null;

  constructor(private readonly entities: EntityDocument, private readonly id: string) {}

  apply(): AffectedChunk[] {
    const existing = this.entities.get(this.id);
    if (existing) {
      this.snapshot = { ...existing, props: { ...existing.props } };
      this.entities.remove(this.id);
    }
    return [];
  }

  revert(): void {
    if (this.snapshot) {
      this.entities.restore(this.snapshot);
    }
  }
}

export class UpdateEntityCommand implements Command {
  readonly name = "update_entity";
  private previous: Entity | null = null;

  constructor(
    private readonly entities: EntityDocument,
    private readonly id: string,
    private readonly patch: Partial<Pick<Entity, "tileX" | "tileY">> & {
      props?: Record<string, unknown>;
    },
  ) {}

  apply(): AffectedChunk[] {
    const existing = this.entities.get(this.id);
    if (existing) {
      this.previous = { ...existing, props: { ...existing.props } };
      this.entities.update(this.id, this.patch);
    }
    return [];
  }

  revert(): void {
    if (this.previous) {
      this.entities.restore(this.previous);
    }
  }
}