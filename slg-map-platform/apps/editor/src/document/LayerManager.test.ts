// 图层状态管理单元测试(M2 §9.1)。

import { describe, expect, it } from "vitest";
import { LAYER_ORDER, LayerManager } from "./LayerManager";

describe("LayerManager", () => {
  it("layer_manager_set_active", () => {
    const manager = new LayerManager();
    expect(manager.getActive()).toBe("terrain");
    manager.setActive("feature");
    expect(manager.getActive()).toBe("feature");
    // setActive 后其他层 active=false。
    for (const layer of manager.getAll()) {
      expect(layer.active).toBe(layer.kind === "feature");
    }
    manager.setActive("region");
    expect(manager.getActive()).toBe("region");
    for (const layer of manager.getAll()) {
      expect(layer.active).toBe(layer.kind === "region");
    }
  });

  it("layer_manager_toggle_visibility", () => {
    const manager = new LayerManager();
    // 初始全部可见。
    expect(manager.getAll().every((l) => l.visible)).toBe(true);
    manager.toggleVisibility("terrain");
    expect(manager.getAll().find((l) => l.kind === "terrain")?.visible).toBe(
      false,
    );
    // 其他图层不受影响。
    for (const kind of LAYER_ORDER) {
      if (kind !== "terrain") {
        expect(manager.getAll().find((l) => l.kind === kind)?.visible).toBe(
          true,
        );
      }
    }
    // 再次切换恢复可见。
    manager.toggleVisibility("terrain");
    expect(manager.getAll().find((l) => l.kind === "terrain")?.visible).toBe(
      true,
    );
    // 透明度钳制到 0–1。
    manager.setOpacity("feature", 1.5);
    expect(manager.getAll().find((l) => l.kind === "feature")?.opacity).toBe(
      1,
    );
    manager.setOpacity("feature", -0.2);
    expect(manager.getAll().find((l) => l.kind === "feature")?.opacity).toBe(
      0,
    );
  });
});
