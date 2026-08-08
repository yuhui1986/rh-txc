// PixiJS 场景控制器(M1 §6.1,M2 §4.2 扩展多图层)。
// 由 EditorCanvas 在 useEffect 中创建/销毁(§11 禁令 8)。

import { Application, Container } from "pixi.js";
import type { ChunkCoord, MapDocument } from "../document/MapDocument";
import type { LayerKind } from "../document/LayerManager";
import { LayerRenderer } from "./LayerRenderer";
import { GridOverlay } from "./GridOverlay";
import { SelectionOverlay } from "./SelectionOverlay";
import { EntityRenderer } from "./EntityRenderer";
import { RegionOverlay } from "./RegionOverlay";
import { ResourceHeatmapRenderer } from "./ResourceHeatmapRenderer";
import { MoveCostOverlay } from "./MoveCostOverlay";
import { LODManager } from "./LODManager";

/** 编辑器画布场景:渲染手动驱动,无默认 ticker 帧循环(§11 禁令 5)。 */
export class PixiApp {
  readonly app = new Application();
  /** 平移/缩放统一作用于此容器(§11 禁令 4)。 */
  readonly viewportContainer = new Container();
  /** 多图层渲染(M2 §4.2,z 序:terrain→passability)。 */
  layerRenderer!: LayerRenderer;
  /** 网格线 overlay(§4.2 层级:图层之上)。 */
  readonly gridOverlay = new GridOverlay();
  /** 矩形选区 overlay(§4.2 层级:最上)。 */
  readonly selectionOverlay = new SelectionOverlay();
  /** 实体渲染(M2 §5.3,挂载于 LayerRenderer 预留的 entity 层容器)。 */
  readonly entityRenderer = new EntityRenderer();
  /** 区划边界 overlay(M2 §6.3,图层之上、网格之下)。 */
  readonly regionOverlay = new RegionOverlay();
  /** M14-T2:资源热力图覆盖层。 */
  readonly heatmapRenderer = new ResourceHeatmapRenderer();
  /** M9:移速覆盖层。 */
  readonly moveCostOverlay = new MoveCostOverlay();
  /** M14-T3:LOD 管理器。 */
  readonly lodManager = new LODManager();

  private resizeObserver: ResizeObserver | null = null;
  private initialized = false;

  async init(host: HTMLElement): Promise<void> {
    await this.app.init({
      resizeTo: host,
      background: 0x18181b,
      antialias: false,
      // 架构选型为 WebGL2;PixiJS 8 默认偏好 webgpu,此处显式固定。
      preference: "webgl",
      hello: false,
    });
    host.appendChild(this.app.canvas);
    this.app.ticker.stop();
    this.app.stage.addChild(this.viewportContainer);
    this.layerRenderer = new LayerRenderer(this.app);
    this.viewportContainer.addChild(this.layerRenderer.layer);
    this.layerRenderer.entityContainer.addChild(this.entityRenderer.layer);
    this.viewportContainer.addChild(this.regionOverlay.layer);
    this.viewportContainer.addChild(this.gridOverlay.layer);
    this.viewportContainer.addChild(this.heatmapRenderer.layer);
    this.viewportContainer.addChild(this.moveCostOverlay.layer);
    this.viewportContainer.addChild(this.selectionOverlay.layer);
    // ticker 已停,窗口尺寸变化后需手动补一帧。
    this.resizeObserver = new ResizeObserver(() => this.render());
    this.resizeObserver.observe(host);
    this.initialized = true;
  }

  /** 全量渲染一张地图:重建所有图层的 chunk 纹理与 sprite。 */
  setDocument(doc: MapDocument): void {
    this.layerRenderer.setDocument(doc);
    this.gridOverlay.setMapInfo(doc.info);
    this.selectionOverlay.setMapInfo(doc.info);
    this.entityRenderer.clear();
    this.regionOverlay.setDocument(doc);
    this.heatmapRenderer.setDocument(doc);
    this.moveCostOverlay.setDocument(doc);
    this.render();
  }

  /** 数据修改后增量更新受影响 chunk 的纹理(§11 禁令 3)。 */
  updateChunks(coords: ChunkCoord[], doc: MapDocument): void {
    this.layerRenderer.updateChunks(coords, doc);
    this.heatmapRenderer.invalidateCache();
    this.render();
  }

  /** 图层可见性(M2 §4.1)。 */
  setLayerVisible(kind: LayerKind, visible: boolean): void {
    this.layerRenderer.setVisible(kind, visible);
    this.render();
  }

  /** 图层透明度(M2 §4.1)。 */
  setLayerOpacity(kind: LayerKind, opacity: number): void {
    this.layerRenderer.setOpacity(kind, opacity);
    this.render();
  }

  /** 设置 LOD 等级(§7.2):更新所有 ChunkRenderer 的 LOD 并重绘。 */
  setLODLevel(level: number): void {
    this.layerRenderer.setLODLevel(level);
  }

  /** 手动渲染一帧。 */
  render(): void {
    if (this.initialized) {
      this.app.render();
    }
  }

  destroy(): void {
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    if (!this.initialized) {
      return;
    }
    this.entityRenderer.destroy();
    this.heatmapRenderer.destroy();
    this.moveCostOverlay.destroy();
    this.regionOverlay.destroy();
    this.layerRenderer.destroy();
    this.gridOverlay.destroy();
    this.selectionOverlay.destroy();
    this.app.destroy(true, { children: true });
    this.initialized = false;
  }
}
