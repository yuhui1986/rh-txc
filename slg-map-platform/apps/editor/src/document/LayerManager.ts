// 图层状态管理(M2 §4.1):6 个图层的可见性/透明度/活跃层。

export type LayerKind =
  | "terrain"
  | "feature"
  | "resource" // level + resource 合并显示
  | "region"
  | "entity"
  | "passability" // flags bit0 派生
  | "elevation"; // M14:高度覆盖层

/** §4.2 z 序(即 addChild 顺序,§11 禁令 8)。 */
export const LAYER_ORDER: LayerKind[] = [
  "terrain",
  "elevation",
  "feature",
  "resource",
  "region",
  "entity",
  "passability",
];

export interface LayerState {
  kind: LayerKind;
  visible: boolean;
  /** 0–1。 */
  opacity: number;
  /** 是否为当前编辑目标。 */
  active: boolean;
}

/** 图层状态容器;初始全部可见、不透明,活跃层为 terrain。 */
export class LayerManager {
  private layers: Map<LayerKind, LayerState>;

  constructor() {
    this.layers = new Map(
      LAYER_ORDER.map((kind) => [
        kind,
        { kind, visible: true, opacity: 1, active: kind === "terrain" },
      ]),
    );
  }

  /** 获取所有图层状态(按 z 序)。 */
  getAll(): LayerState[] {
    return LAYER_ORDER.map((kind) => ({ ...this.layers.get(kind)! }));
  }

  /** 切换可见性。 */
  toggleVisibility(kind: LayerKind): void {
    const layer = this.layers.get(kind);
    if (layer) {
      layer.visible = !layer.visible;
    }
  }

  /** 设置透明度(钳制到 0–1)。 */
  setOpacity(kind: LayerKind, opacity: number): void {
    const layer = this.layers.get(kind);
    if (layer) {
      layer.opacity = Math.min(Math.max(opacity, 0), 1);
    }
  }

  /** 设置活跃图层(同时取消其他图层的 active)。 */
  setActive(kind: LayerKind): void {
    for (const layer of this.layers.values()) {
      layer.active = layer.kind === kind;
    }
  }

  /** 获取当前活跃图层。 */
  getActive(): LayerKind {
    for (const layer of this.layers.values()) {
      if (layer.active) {
        return layer.kind;
      }
    }
    return "terrain";
  }
}
