// PathFinder 单元测试(M4-T3,§8 客户端寻路编排):
// 区域计算 / flags 拼装 / 真实 WASM A*(经 ChunkLoader.loadChunk 按需拉 chunk)/
// 边界重试(§4.2.1)/ 失败分支与中文提示。

import { beforeAll, describe, expect, it, vi } from "vitest";
import { CHUNK_SIZE } from "../canvas/ChunkRenderer";
import type { ChunkRenderer } from "../canvas/ChunkRenderer";
import { initTestWasm, makeChunkJs } from "../test/fixture";
import { wasm_encode_chunk } from "../wasm/pkg/map_core.js";
import type { ChunkTileData } from "../wasm/map_core";
import { ChunkLoader } from "./ChunkLoader";
import type { ChunkDataSource, ChunkGridInfo } from "./ChunkLoader";
import {
  MAX_BOUNDARY_RETRIES,
  PathFinder,
  REGION_PAD_CHUNKS,
  buildRegionFlags,
  computePathCost,
  computeSearchRegion,
  decodeFlatPath,
} from "./PathFinder";
import type { FindPathImpl, SearchRegion } from "./PathFinder";

/** 测试地图:8×8 chunk = 512×512 tile。 */
const CHUNKS = 8;
const TILES = CHUNKS * CHUNK_SIZE;

/**
 * 测试地形:
 * - 竖直墙 x=256:仅缺口 y ∈ [250, 262) 可通行;
 * - 以 (100,100) 为中心、半边长 60 的封闭方形壕沟(无缺口,构造无解用例)。
 */
function walkable(x: number, y: number): boolean {
  if (x === 256 && (y < 250 || y >= 262)) {
    return false;
  }
  const dx = Math.abs(x - 100);
  const dy = Math.abs(y - 100);
  if (Math.max(dx, dy) === 60) {
    return false;
  }
  return true;
}

let chunkBytes: Map<string, Uint8Array>;

beforeAll(async () => {
  await initTestWasm();
  chunkBytes = new Map();
  for (let cy = 0; cy < CHUNKS; cy++) {
    for (let cx = 0; cx < CHUNKS; cx++) {
      const flags = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);
      for (let ly = 0; ly < CHUNK_SIZE; ly++) {
        for (let lx = 0; lx < CHUNK_SIZE; lx++) {
          flags[ly * CHUNK_SIZE + lx] = walkable(cx * CHUNK_SIZE + lx, cy * CHUNK_SIZE + ly) ? 1 : 0;
        }
      }
      const bytes = wasm_encode_chunk(makeChunkJs(cx, cy, 1, flags)) as unknown as Uint8Array;
      chunkBytes.set(`${cx},${cy}`, bytes);
    }
  }
}, 60000);

class MapSource implements ChunkDataSource {
  fetchChunkBinary(cx: number, cy: number): Promise<Uint8Array> {
    const b = chunkBytes.get(`${cx},${cy}`);
    return b ? Promise.resolve(b) : Promise.reject(new Error(`missing chunk ${cx},${cy}`));
  }
}

class FailingSource implements ChunkDataSource {
  fetchChunkBinary(): Promise<Uint8Array> {
    return Promise.reject(new Error("boom"));
  }
}

function makeRendererStub(): ChunkRenderer {
  return {
    addChunk: vi.fn(),
    removeChunk: vi.fn(),
    setTier: vi.fn(),
    applyCulling: vi.fn(),
  } as unknown as ChunkRenderer;
}

const GRID: ChunkGridInfo = { chunksX: CHUNKS, chunksY: CHUNKS, totalChunks: CHUNKS * CHUNKS };

/** 无预载的加载器:寻路必须经 loadChunk 按需拉取。 */
function makeLoader(): ChunkLoader {
  return new ChunkLoader(new MapSource(), makeRendererStub(), GRID);
}

/** 全通行 stub 加载器(边界重试用假实现测试,不走真实 chunk 数据)。 */
function makeStubLoader(): ChunkLoader {
  const stub = {
    loadChunk: (cx: number, cy: number): Promise<ChunkTileData | null> =>
      Promise.resolve({
        cx,
        cy,
        terrain: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        feature: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        level: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        resource: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        region: [],
        elevation: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE),
        flags: new Uint8Array(CHUNK_SIZE * CHUNK_SIZE).fill(1),
      }),
  };
  return stub as unknown as ChunkLoader;
}

describe("computeSearchRegion(§4.2.1)", () => {
  it("包围盒外扩 8 chunk 并 clamp 到地图范围(半开矩形)", () => {
    const r = computeSearchRegion(100, 120, 140, 90, 2048, 1536);
    expect(r).toEqual({ x: 0, y: 0, w: 653, h: 633 });
  });

  it("重试外扩 extraPadChunks 生效", () => {
    const r = computeSearchRegion(1200, 800, 1050, 820, 2048, 1536, REGION_PAD_CHUNKS);
    expect(r.x).toBe(26); // min(1200,1050) - 1024
    expect(r.y).toBe(0); // 800-1024 < 0 → clamp
    expect(r.w).toBe(2022); // max(1200,1050)+1024+1 超出 2048 → clamp
    expect(r.h).toBe(1536);
  });

  it("小地图 clamp 至整图", () => {
    const r = computeSearchRegion(0, 0, 0, 0, 10, 10);
    expect(r).toEqual({ x: 0, y: 0, w: 10, h: 10 });
  });
});

describe("buildRegionFlags(§4.2)", () => {
  it("按行主序拼 bit0,跨 chunk 边界正确,并触发按需加载", async () => {
    const loader = makeLoader();
    const region: SearchRegion = { x: 250, y: 250, w: 20, h: 20 };
    const flags = await buildRegionFlags(loader, region);
    expect(flags).not.toBeNull();
    expect(flags!.length).toBe(400);
    // 缺口 (256,255) 可通行;墙 (256,265) 不可通行。
    expect(flags![(255 - 250) * 20 + (256 - 250)]).toBe(1);
    expect(flags![(265 - 250) * 20 + (256 - 250)]).toBe(0);
    // 区域横跨 chunk 3/4,均按需加载成功。
    expect(loader.isLoaded(3, 3)).toBe(true);
    expect(loader.isLoaded(4, 3)).toBe(true);
  });

  it("任一 chunk 拉取失败返回 null", async () => {
    const loader = new ChunkLoader(new FailingSource(), makeRendererStub(), {
      chunksX: 1,
      chunksY: 1,
      totalChunks: 1,
    });
    expect(await buildRegionFlags(loader, { x: 0, y: 0, w: 4, h: 4 })).toBeNull();
  });
});

describe("PathFinder × WASM A*(真实集成)", () => {
  it("pathfinding_straight:开阔地直线可达,代价 = 步数 × 10", async () => {
    const finder = new PathFinder(makeLoader(), TILES, TILES);
    const res = await finder.findPath(10, 450, 200, 450);
    expect(res.found).toBe(true);
    expect(res.error).toBeUndefined();
    expect(res.path[0]).toEqual([10, 450]);
    expect(res.path[res.path.length - 1]).toEqual([200, 450]);
    expect(res.path.length).toBe(191);
    expect(res.cost).toBe(1900);
    for (let i = 1; i < res.path.length; i++) {
      expect(Math.abs(res.path[i][0] - res.path[i - 1][0])).toBeLessThanOrEqual(1);
      expect(Math.abs(res.path[i][1] - res.path[i - 1][1])).toBeLessThanOrEqual(1);
    }
  });

  it("pathfinding_detour:跨墙寻路必经缺口,全程只走可通行 tile", async () => {
    const finder = new PathFinder(makeLoader(), TILES, TILES);
    const res = await finder.findPath(100, 300, 400, 300);
    expect(res.found).toBe(true);
    // 路径横穿墙 x=256,且只允许在缺口 y ∈ [250,262) 处穿越。
    const crossings = res.path.filter(([x]) => x === 256);
    expect(crossings.length).toBeGreaterThan(0);
    for (const [, y] of crossings) {
      expect(y).toBeGreaterThanOrEqual(250);
      expect(y).toBeLessThan(262);
    }
    for (const [x, y] of res.path) {
      expect(walkable(x, y)).toBe(true);
    }
    expect(res.cost).toBeGreaterThan(3000); // 绕行代价 > 直线 300 格
  });

  it("目的地被阻挡:返回中文错误", async () => {
    const finder = new PathFinder(makeLoader(), TILES, TILES);
    const res = await finder.findPath(250, 300, 256, 300); // (256,300) 是墙
    expect(res.found).toBe(false);
    expect(res.path).toEqual([]);
    expect(res.cost).toBe(0);
    expect(res.error).toContain("目的地");
  });

  it("无解(封闭壕沟):返回无路提示", async () => {
    const finder = new PathFinder(makeLoader(), TILES, TILES);
    const res = await finder.findPath(100, 100, 400, 400); // 起点在封闭壕沟内
    expect(res.found).toBe(false);
    expect(res.error).toContain("未找到可用路径");
  });

  it("chunk 数据源失败:返回加载失败提示", async () => {
    const loader = new ChunkLoader(new FailingSource(), makeRendererStub(), {
      chunksX: 1,
      chunksY: 1,
      totalChunks: 1,
    });
    const finder = new PathFinder(loader, CHUNK_SIZE, CHUNK_SIZE);
    const res = await finder.findPath(1, 1, 10, 10);
    expect(res.found).toBe(false);
    expect(res.error).toContain("chunk 数据加载失败");
  });
});

describe("边界重试(§4.2.1,假实现)", () => {
  const BOUNDARY_MSG =
    "search reached region boundary without finding the end; expand the region and retry";

  it("pathfinding_boundary_retry:首次触界后扩大区域重试成功", async () => {
    const calls: SearchRegion[] = [];
    const fake: FindPathImpl = (rx, ry, rw, rh, _flags, sx, sy, ex, ey) => {
      calls.push({ x: rx, y: ry, w: rw, h: rh });
      if (calls.length === 1) {
        throw new Error(BOUNDARY_MSG);
      }
      return new Uint16Array([sx, sy, ex, ey]);
    };
    const finder = new PathFinder(makeStubLoader(), 2048, 1024, fake);
    const res = await finder.findPath(1000, 500, 1050, 520);
    expect(res.found).toBe(true);
    expect(res.path).toEqual([
      [1000, 500],
      [1050, 520],
    ]);
    expect(calls).toHaveLength(2);
    // 第二次区域向外扩 8 chunk(横向可扩;纵向已 clamp 整图高度,保持不变)。
    expect(calls[1].x).toBeLessThan(calls[0].x);
    expect(calls[1].w).toBeGreaterThan(calls[0].w);
    expect(calls[1].h).toBe(calls[0].h);
    expect(calls[1].y).toBe(calls[0].y);
  });

  it("重试 2 次后放弃,返回边界相关中文提示", async () => {
    let attempts = 0;
    const fake: FindPathImpl = () => {
      attempts++;
      throw new Error(BOUNDARY_MSG);
    };
    const finder = new PathFinder(makeStubLoader(), 2048, 1024, fake);
    const res = await finder.findPath(1000, 500, 1050, 520);
    expect(res.found).toBe(false);
    expect(attempts).toBe(MAX_BOUNDARY_RETRIES + 1);
    expect(res.error).toContain("寻路区域");
  });
});

describe("工具函数", () => {
  it("decodeFlatPath / computePathCost:平坦数组解码与 10/14 代价", () => {
    const path = decodeFlatPath(new Uint16Array([0, 0, 1, 0, 2, 1]));
    expect(path).toEqual([
      [0, 0],
      [1, 0],
      [2, 1],
    ]);
    expect(computePathCost(path)).toBe(24); // 直行 10 + 对角 14
    expect(computePathCost([])).toBe(0);
    expect(computePathCost([[3, 7]])).toBe(0);
  });
});