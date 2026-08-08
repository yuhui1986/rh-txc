// 多图层渲染管理(M2 §4.2):每图层独立 Container,按 z 序叠加。

import { Container } from "pixi.js";
import type { Application } from "pixi.js";
import type { ChunkCoord, MapDocument } from "../document/MapDocument";
import { LAYER_ORDER } from "../document/LayerManager";
import type { LayerKind } from "../document/LayerManager";
import { ChunkRenderer } from "./ChunkRenderer";

/**
 * 图层渲染器:terrain/feature/resource/region/passability 各有一组
 * chunk 纹理 sprite(entity 层容器预留,实体渲染见 M2-T3)。
 * addChild 顺序即 z 序(§11 禁令 8):terrain 最底,passability 最上。
 */
export class LayerRenderer {
  /** 全部图层所在容器,挂在 viewportContainer 下。 */
  readonly layer = new Container();

  private readonly containers = new Map<LayerKind, Container>();
  private readonly renderers = new Map<LayerKind, ChunkRenderer>();

  constructor(app: Application) {
    for (const kind of LAYER_ORDER) {
      const container = new Container();
      this.containers.set(kind, container);
      this.layer.addChild(container);
      if (kind !== "entity") {
        const renderer = new ChunkRenderer(app, kind);
        this.renderers.set(kind, renderer);
        container.addChild(renderer.layer);
      }
    }
  }

  /** entity 层容器(T3: EntityRenderer 挂载于此,z 序在 region 与 passability 之间)。 */
  get entityContainer(): Container {
    return this.containers.get("entity")!;
  }

  /** 全量渲染一张地图:所有可渲染图层重建 chunk 纹理。 */
  setDocument(doc: MapDocument): void {
    this.clear();
    for (const chunk of doc.allChunks()) {
      for (const renderer of this.renderers.values()) {
        renderer.addChunk(chunk);
      }
    }
  }

  /** 数据修改后增量更新受影响 chunk(所有可渲染图层,§11 禁令 3)。 */
  updateChunks(coords: ChunkCoord[], doc: MapDocument): void {
    for (const { cx, cy } of coords) {
      const chunk = doc.getChunk(cx, cy);
      if (!chunk) {
        continue;
      }
      for (const renderer of this.renderers.values()) {
        renderer.updateChunk(chunk);
      }
    }
  }

  /** 可见性裁剪(§6.4)应用到所有图层。 */
  applyCulling(visibleKeys: Set<string>): void {
    for (const renderer of this.renderers.values()) {
      renderer.applyCulling(visibleKeys);
    }
  }

  /** 设置 LOD 等级(§7.2):更新所有 ChunkRenderer 的 LOD 并重绘。 */
  setLODLevel(level: number): void {
    for (const renderer of this.renderers.values()) {
      renderer.setLODLevel(level);
    }
  }

  /** 切换图层可见性。 */
  setVisible(kind: LayerKind, visible: boolean): void {
    const container = this.containers.get(kind);
    if (container) {
      container.visible = visible;
    }
  }

  /** 设置图层透明度(0–1)。 */
  setOpacity(kind: LayerKind, opacity: number): void {
    const container = this.containers.get(kind);
    if (container) {
      container.alpha = opacity;
    }
  }

  /** 清空全部图层纹理与 sprite。 */
  clear(): void {
    for (const renderer of this.renderers.values()) {
      renderer.clear();
    }
  }

  destroy(): void {
    for (const renderer of this.renderers.values()) {
      renderer.destroy();
    }
    this.renderers.clear();
    this.containers.clear();
    this.layer.destroy();
  }
}
