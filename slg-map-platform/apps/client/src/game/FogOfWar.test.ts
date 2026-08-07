// FogOfWar 单测(§8:fog_of_war_update — 可见范围正确更新)。
import { describe, expect, it } from "vitest";
import { FogOfWar, FogState } from "./FogOfWar";

const W = 128;
const H = 96;

describe("FogOfWar", () => {
  it("初始状态全图 Hidden", () => {
    const fog = new FogOfWar(W, H);
    expect(fog.getState(0, 0)).toBe(FogState.Hidden);
    expect(fog.getState(W - 1, H - 1)).toBe(FogState.Hidden);
    expect(fog.getState(64, 48)).toBe(FogState.Hidden);
    // 越界按 Hidden 处理且不抛错
    expect(fog.getState(-1, -1)).toBe(FogState.Hidden);
    expect(fog.getState(W, H)).toBe(FogState.Hidden);
  });

  it("fog_of_war_update:半径内圆形视野置 Visible,半径外保持 Hidden", () => {
    const fog = new FogOfWar(W, H);
    const dirty = fog.updateVisibility(50.5, 50.5, 10);
    expect(dirty).not.toBeNull();
    // 圆心
    expect(fog.getState(50, 50)).toBe(FogState.Visible);
    // tile 中心距离 = 8 ≤ 10
    expect(fog.getState(58, 50)).toBe(FogState.Visible);
    // tile 中心距离恰为 10(≤ 判定)
    expect(fog.getState(60, 50)).toBe(FogState.Visible);
    expect(fog.getState(50, 60)).toBe(FogState.Visible);
    // 距离 11 > 10
    expect(fog.getState(61, 50)).toBe(FogState.Hidden);
    expect(fog.getState(50, 61)).toBe(FogState.Hidden);
    // 对角:中心距 sqrt(8²+8²)≈11.3 > 10
    expect(fog.getState(58, 58)).toBe(FogState.Hidden);
    // 脏区恰好是可见圆 bbox(圆心 50.5、r=10 → x∈[40,60])
    expect(dirty).toEqual({ minX: 40, minY: 40, maxX: 60, maxY: 60 });
  });

  it("fog_of_war_update:移动后旧视野降级 Explored、新视野 Visible、未探索保持 Hidden", () => {
    const fog = new FogOfWar(W, H);
    fog.updateVisibility(50.5, 50.5, 10);
    const dirty = fog.updateVisibility(80.5, 50.5, 10);
    expect(fog.getState(50, 50)).toBe(FogState.Explored); // 旧圆心
    expect(fog.getState(60, 50)).toBe(FogState.Explored); // 旧圆边缘
    expect(fog.getState(80, 50)).toBe(FogState.Visible); // 新圆心
    expect(fog.getState(10, 10)).toBe(FogState.Hidden); // 从未探索
    // 脏区 = 旧圆 bbox ∪ 新圆 bbox
    expect(dirty).toEqual({ minX: 40, minY: 40, maxX: 90, maxY: 60 });
  });

  it("同参数重复调用不产生变化(返回 null)", () => {
    const fog = new FogOfWar(W, H);
    expect(fog.updateVisibility(50.5, 50.5, 10)).not.toBeNull();
    expect(fog.updateVisibility(50.5, 50.5, 10)).toBeNull();
  });

  it("贴边圆心:可见圆 clamp 到地图内", () => {
    const fog = new FogOfWar(W, H);
    const dirty = fog.updateVisibility(0.5, 0.5, 5);
    expect(dirty).toEqual({ minX: 0, minY: 0, maxX: 5, maxY: 5 });
    expect(fog.getState(0, 0)).toBe(FogState.Visible);
    expect(fog.getState(5, 0)).toBe(FogState.Visible); // 中心距 5 ≤ 5
    expect(fog.getState(6, 0)).toBe(FogState.Hidden);
  });

  it("圆心完全在地图外:无旧视野返回 null;有旧视野则整圆降级 Explored", () => {
    const fog = new FogOfWar(W, H);
    // 无旧视野且圆与地图不相交:无脏区、无异常
    expect(fog.updateVisibility(-100, -100, 5)).toBeNull();
    expect(fog.getState(0, 0)).toBe(FogState.Hidden);
    // 有旧视野:旧圆降级为 Explored,脏区为旧圆 bbox
    fog.updateVisibility(0.5, 0.5, 5);
    expect(fog.getState(0, 0)).toBe(FogState.Visible);
    const dirty = fog.updateVisibility(-100, -100, 5);
    expect(fog.getState(0, 0)).toBe(FogState.Explored);
    expect(dirty).toEqual({ minX: 0, minY: 0, maxX: 5, maxY: 5 });
  });

  it("reset:全图回到 Hidden 并返回全图脏区", () => {
    const fog = new FogOfWar(W, H);
    fog.updateVisibility(50.5, 50.5, 10);
    fog.updateVisibility(80.5, 50.5, 10);
    const dirty = fog.reset();
    expect(dirty).toEqual({ minX: 0, minY: 0, maxX: W - 1, maxY: H - 1 });
    expect(fog.getState(50, 50)).toBe(FogState.Hidden);
    expect(fog.getState(80, 50)).toBe(FogState.Hidden);
    // reset 后同参数可再次展开视野(lastKey 已清除)
    expect(fog.updateVisibility(50.5, 50.5, 10)).not.toBeNull();
    expect(fog.getState(50, 50)).toBe(FogState.Visible);
  });

  it("radius<=0 不产生视野", () => {
    const fog = new FogOfWar(W, H);
    expect(fog.updateVisibility(50.5, 50.5, 0)).toBeNull();
    expect(fog.getState(50, 50)).toBe(FogState.Hidden);
  });

  it("exploredChunks:Hidden→已探索登记 chunk 坐标,reset 清空(迷雾裁剪用,M4 性能修复)", () => {
    // chunkSize 默认 64:圆心 (32.5,32.5) r=30 → 覆盖 tile x∈[2,62],全在 chunk (0,0);
    // 圆心移到 (100.5,32.5) 后新覆盖 x∈[70,127] → 登记 chunk (1,0)。
    const fog = new FogOfWar(W, H);
    fog.updateVisibility(32.5, 32.5, 30);
    expect(fog.exploredChunks.has("0,0")).toBe(true);
    expect(fog.exploredChunks.has("1,0")).toBe(false);
    fog.updateVisibility(100.5, 32.5, 30);
    expect(fog.exploredChunks.has("1,0")).toBe(true);
    expect(fog.exploredChunks.size).toBe(2);
    fog.reset();
    expect(fog.exploredChunks.size).toBe(0);
  });
});