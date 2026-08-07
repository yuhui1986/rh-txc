// 实体渲染(M2 §5.3):每实体一个 Container = 半透明色块(按 footprint 矩形)+
// 居中图标字符(占位用类型名首字,禁令 9 内置字体);选中实体显示高亮边框。
// 挂载于 LayerRenderer 预留的 entity 层容器(region 与 passability 之间)。

import { Container, Graphics, Text } from "pixi.js";
import type { Entity } from "../document/EntityDocument";
import { ENTITY_REGISTRY } from "../document/EntityRegistry";
import { TILE_PX } from "../utils/constants";

export class EntityRenderer {
  readonly layer = new Container();
  private readonly sprites = new Map<string, Container>();
  private selectedId: string | null = null;

  /** 全量重建(加载地图、undo/redo 后)。 */
  setEntities(entities: Entity[]): void {
    for (const sprite of this.sprites.values()) {
      sprite.destroy({ children: true });
    }
    this.sprites.clear();
    for (const entity of entities) {
      const sprite = this.build(entity);
      if (sprite) {
        this.sprites.set(entity.id, sprite);
        this.layer.addChild(sprite);
      }
    }
    this.applyHighlight();
  }

  /** 单实体新增/更新。 */
  upsert(entity: Entity): void {
    const old = this.sprites.get(entity.id);
    if (old) {
      old.destroy({ children: true });
    }
    const sprite = this.build(entity);
    if (sprite) {
      this.sprites.set(entity.id, sprite);
      this.layer.addChild(sprite);
    }
    this.applyHighlight();
  }

  removeEntity(id: string): void {
    const sprite = this.sprites.get(id);
    if (sprite) {
      sprite.destroy({ children: true });
      this.sprites.delete(id);
    }
    if (this.selectedId === id) {
      this.selectedId = null;
    }
  }

  /** 设置选中实体(高亮边框);null 清除高亮。 */
  setSelected(id: string | null): void {
    this.selectedId = id;
    this.applyHighlight();
  }

  clear(): void {
    for (const sprite of this.sprites.values()) {
      sprite.destroy({ children: true });
    }
    this.sprites.clear();
    this.selectedId = null;
  }

  destroy(): void {
    this.clear();
    this.layer.destroy();
  }

  private applyHighlight(): void {
    for (const [id, sprite] of this.sprites) {
      const highlight = sprite.getChildByLabel("highlight");
      if (highlight) {
        highlight.visible = id === this.selectedId;
      }
    }
  }

  /** 构建单个实体 Container(色块 + 图标 + 隐藏的高亮框);注册表缺失时跳过。 */
  private build(entity: Entity): Container | null {
    const def = ENTITY_REGISTRY[entity.typeKey];
    if (!def) {
      return null;
    }
    const container = new Container();
    container.label = entity.id;

    const x0 = (entity.tileX + def.footprint.offsetX) * TILE_PX;
    const y0 = (entity.tileY + def.footprint.offsetY) * TILE_PX;
    const w = def.footprint.w * TILE_PX;
    const h = def.footprint.h * TILE_PX;

    const g = new Graphics();
    g.rect(x0, y0, w, h).fill({ color: def.color, alpha: 0.5 });
    g.rect(x0, y0, w, h).stroke({ width: 1, color: def.color, alpha: 0.9 });
    container.addChild(g);

    // 图标字符:注册表 icon 为占位 token,按设计 §5.3 以类型名首字渲染。
    const fontSize = Math.max(
      10,
      Math.floor(TILE_PX * Math.min(def.footprint.w, def.footprint.h) * 0.62),
    );
    const text = new Text({
      text: def.label.charAt(0),
      style: { fontSize, fill: 0xffffff, fontFamily: "sans-serif", align: "center" },
    });
    text.anchor.set(0.5);
    text.x = x0 + w / 2;
    text.y = y0 + h / 2;
    container.addChild(text);

    // 选中高亮边框(默认隐藏)。
    const highlight = new Graphics();
    highlight.rect(x0 - 1, y0 - 1, w + 2, h + 2).stroke({ width: 2, color: 0xffffff });
    highlight.label = "highlight";
    highlight.visible = false;
    container.addChild(highlight);
    return container;
  }
}