// 视口坐标转换单元测试(M1 §9.1)。纯函数测试,不依赖 DOM/WebGL。

import { describe, expect, it } from "vitest";
import type { MapInfo } from "../document/MapDocument";
import { CHUNK_PX, TILE_PX } from "../utils/constants";
import {
  ViewportController,
  getVisibleChunks,
  screenToTile,
  screenToWorld,
  tileToWorld,
  worldToScreen,
  worldToTile,
} from "./ViewportController";
import type { ViewportRect, ViewportState } from "./ViewportController";
import type { ViewportStatus } from "./ViewportController";
import type { PixiApp } from "./PixiApp";

const viewport: ViewportState = {
  x: 120,
  y: 340,
  screenWidth: 1920,
  screenHeight: 1080,
  zoom: 2,
};

const mapInfo: MapInfo = {
  width: 2048,
  height: 1536,
  chunksX: 32,
  chunksY: 24,
};

describe("ViewportController 坐标转换", () => {
  it("screen_to_world_round_trip", () => {
    const screen = { x: 200, y: 100 };
    const world = screenToWorld(screen, viewport);
    expect(world).toEqual({ x: 220, y: 390 });
    expect(worldToScreen(world, viewport)).toEqual(screen);
    // zoom=1 时往返同样可逆。
    const v1 = { ...viewport, zoom: 1 };
    const w1 = screenToWorld(screen, v1);
    expect(worldToScreen(w1, v1)).toEqual(screen);
  });

  it("world_to_tile", () => {
    expect(worldToTile({ x: 0, y: 0 })).toEqual({ x: 0, y: 0 });
    expect(worldToTile({ x: 7, y: 7 })).toEqual({ x: 0, y: 0 });
    expect(worldToTile({ x: 8, y: 16 })).toEqual({ x: 1, y: 2 });
    expect(worldToTile({ x: 17, y: 25 })).toEqual({ x: 2, y: 3 });
    expect(tileToWorld({ x: 2, y: 3 })).toEqual({ x: 16, y: 24 });
  });

  it("screen_to_tile", () => {
    expect(screenToTile({ x: 16, y: 16 }, viewport)).toEqual({
      x: 16,
      y: 43,
    });
  });

  it("get_visible_chunks", () => {
    // 高取 CHUNK_PX-1,避开底边恰好落在 chunk 边界上的退化情形
    // (实现为包含式裁剪,边界相邻的 chunk 也会保留以防平移抖动)。
    const rect: ViewportRect = {
      x: 0,
      y: 0,
      w: 2.5 * CHUNK_PX,
      h: CHUNK_PX - 1,
    };
    expect(getVisibleChunks(rect, mapInfo)).toEqual([
      { cx: 0, cy: 0 },
      { cx: 1, cy: 0 },
      { cx: 2, cy: 0 },
    ]);
    // 视口越过地图右下角:结果被钳制到最后一个 chunk。
    const corner: ViewportRect = {
      x: 32 * CHUNK_PX - 100,
      y: 24 * CHUNK_PX - 100,
      w: 1000,
      h: 1000,
    };
    expect(getVisibleChunks(corner, mapInfo)).toEqual([{ cx: 31, cy: 23 }]);
  });
});

describe("ViewportController.centerOn (M2-T5)", () => {
  function makeFakeView() {
    const positions: Array<[number, number]> = [];
    const view = {
      app: { screen: { width: 800, height: 600 } },
      viewportContainer: {
        position: {
          set: (x: number, y: number) => {
            positions.push([x, y]);
          },
        },
        scale: { set: () => {} },
      },
      layerRenderer: { applyCulling: () => {} },
      regionOverlay: { redraw: () => {} },
      heatmapRenderer: { redraw: () => {} },
      moveCostOverlay: { redraw: () => {} },
      lodManager: { update: () => false, currentLevel: 0 },
      setLODLevel: () => {},
      gridOverlay: { redraw: () => {} },
      selectionOverlay: { redraw: () => {} },
      render: () => {},
    };
    return { view, positions };
  }

  it("center_on_centers_target_and_clamps_to_map", () => {
    const { view, positions } = makeFakeView();
    const statuses: ViewportStatus[] = [];
    const controller = new ViewportController(
      view as unknown as PixiApp,
      mapInfo,
      (s) => statuses.push(s),
    );
    // 中心导航:视口左上角 = 目标点 - 半个视口(800×600, zoom=1)。
    controller.centerOn(1000, 800);
    expect(positions[positions.length - 1]).toEqual([-600, -500]);
    expect(statuses[statuses.length - 1]).toMatchObject({
      worldX: 600,
      worldY: 500,
      worldWidth: 800,
      worldHeight: 600,
    });
    // 越出左上:钳制到 0。
    controller.centerOn(-100, -100);
    expect(statuses[statuses.length - 1]).toMatchObject({ worldX: 0, worldY: 0 });
    // 越出右下:钳制到世界尺寸 - 视口尺寸。
    controller.centerOn(mapInfo.width * TILE_PX, mapInfo.height * TILE_PX);
    expect(positions[positions.length - 1]).toEqual([
      -(mapInfo.width * TILE_PX - 800),
      -(mapInfo.height * TILE_PX - 600),
    ]);
  });
});

