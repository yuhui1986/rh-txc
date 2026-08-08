// EntityDocument 单元测试(M2 §9.1 强制测试名)。

import { describe, expect, it } from "vitest";
import { EntityDocument, EntityKind } from "./EntityDocument";

describe("EntityDocument", () => {
  it("entity_add_remove", () => {
    const doc = new EntityDocument({ width: 128, height: 128 });
    const entity = doc.add(EntityKind.Building, "house_small", 10, 10);
    expect(entity.id).toBeTypeOf("string");
    expect(doc.getAll()).toHaveLength(1);
    expect(doc.get(entity.id)?.typeKey).toBe("house_small");
    expect(doc.remove(entity.id)).toBe(true);
    expect(doc.getAll()).toHaveLength(0);
    expect(doc.remove(entity.id)).toBe(false);
  });

  it("entity_hit_test", () => {
    const doc = new EntityDocument({ width: 128, height: 128 });
    const entity = doc.add(EntityKind.Building, "house_small", 10, 10); // 2×2
    // 必须按 footprint 覆盖判断(禁令 5)。
    expect(doc.hitTest(10, 10)?.id).toBe(entity.id);
    expect(doc.hitTest(11, 11)?.id).toBe(entity.id);
    expect(doc.hitTest(12, 10)).toBeNull();
    expect(doc.hitTest(9, 9)).toBeNull();
  });

  it("entity_can_place_collision", () => {
    const doc = new EntityDocument({ width: 128, height: 128 });
    expect(doc.canPlace(EntityKind.Building, "house_small", 10, 10)).toBe(true);
    doc.add(EntityKind.Building, "house_small", 10, 10); // 占 (10,10)-(11,11)
    expect(doc.canPlace(EntityKind.Building, "house_small", 11, 11)).toBe(false); // 碰撞
    expect(doc.canPlace(EntityKind.Building, "house_small", 12, 10)).toBe(true); // 相邻不碰撞
    expect(doc.canPlace(EntityKind.Building, "house_small", 127, 127)).toBe(false); // 超出地图
  });
});
describe("hydrate", () => {
  it("批量载入保留原 id 且后续 add 不冲突", () => {
    const doc = new EntityDocument();
    doc.hydrate([
      { id: "e3", kind: EntityKind.Building, typeKey: "house_small", tileX: 1, tileY: 2, props: { owner: 2 } },
      { id: "e7", kind: EntityKind.Special, typeKey: "special_landmark", tileX: 5, tileY: 5, props: {} },
    ]);
    expect(doc.getAll().map((e) => e.id).sort()).toEqual(["e3", "e7"]);
    expect(doc.get("e3")?.props.owner).toBe(2);
    const added = doc.add(EntityKind.Building, "house_small", 9, 9);
    expect(added.id).toBe("e8");
  });

  it("载入空列表后 add 从 e1 开始", () => {
    const doc = new EntityDocument();
    doc.hydrate([]);
    expect(doc.add(EntityKind.Building, "house_small", 0, 0).id).toBe("e1");
  });
});
