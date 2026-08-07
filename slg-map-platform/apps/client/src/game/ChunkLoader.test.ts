// ChunkLoader 单元测试(M4 §8:chunk_loader_load_unload):
// 视口移动后 chunk 正确加载/卸载(卸载只释放纹理,tile 数据保留,§10.4),
// 以及可重试错误(断线)不记失败、重连后可恢复的语义。
import { beforeAll, describe, expect, it, vi } from "vitest";
import { CHUNK_PX } from "../canvas/ChunkRenderer";
import type { ChunkRenderer } from "../canvas/ChunkRenderer";
import { initTestWasm, makeChunkJs, waitFor } from "../test/fixture";
import { wasm_encode_chunk } from "../wasm/pkg/map_core.js";
import type { ViewportRect } from "../canvas/ViewportController";
import { ChunkLoader, RetryableChunkError } from "./ChunkLoader";
import type { ChunkDataSource, ChunkGridInfo } from "./ChunkLoader";

const GRID_X = 8;
const GRID_Y = 2;

/** 内存数据源:按坐标查预编码 chunk;可注入一次性/永久失败。 */
class MapSource implements ChunkDataSource {
  readonly fetchCount = new Map<string, number>();

  constructor(
    private readonly bytes: Map<string, Uint8Array>,
    private readonly failOnce = new Set<string>(),
    private readonly failAlways = new Set<string>(),
  ) {}

  fetchChunkBinary(cx: number, cy: number): Promise<Uint8Array> {
    const key = `${cx},${cy}`;
    this.fetchCount.set(key, (this.fetchCount.get(key) ?? 0) + 1);
    if (this.failAlways.has(key)) {
      return Promise.reject(new Error(`boom ${key}`));
    }
    if (this.failOnce.has(key)) {
      this.failOnce.delete(key);
      return Promise.reject(new RetryableChunkError(`模拟断线 ${key}`));
    }
    const b = this.bytes.get(key);
    return b ? Promise.resolve(b) : Promise.reject(new Error(`missing ${key}`));
  }
}

function makeRendererStub() {
  return {
    addChunk: vi.fn(),
    removeChunk: vi.fn(),
    setTier: vi.fn(),
    applyCulling: vi.fn(),
  } as unknown as ChunkRenderer & {
    addChunk: ReturnType<typeof vi.fn>;
    removeChunk: ReturnType<typeof vi.fn>;
    setTier: ReturnType<typeof vi.fn>;
    applyCulling: ReturnType<typeof vi.fn>;
  };
}

function rect(cx: number, chunksWide: number): ViewportRect {
  return { x: cx * CHUNK_PX, y: 0, w: chunksWide * CHUNK_PX, h: CHUNK_PX, zoom: 1 };
}

let chunkBytes: Map<string, Uint8Array>;

beforeAll(async () => {
  await initTestWasm();
  chunkBytes = new Map();
  for (let cy = 0; cy < GRID_Y; cy++) {
    for (let cx = 0; cx < GRID_X; cx++) {
      const bytes = wasm_encode_chunk(makeChunkJs(cx, cy, cx * 10 + 1)) as unknown as Uint8Array;
      chunkBytes.set(`${cx},${cy}`, bytes);
    }
  }
}, 30000);

describe("ChunkLoader 流式加载", () => {
  it("chunk_loader_load_unload:视口移动后 chunk 正确加载/卸载(数据保留)", async () => {
    const renderer = makeRendererStub();
    const source = new MapSource(chunkBytes);
    const grid: ChunkGridInfo = { chunksX: GRID_X, chunksY: GRID_Y, totalChunks: GRID_X * GRID_Y };
    const loader = new ChunkLoader(source, renderer, grid);

    // 视口 A:可见 chunk (0..1,0),缓冲 2 -> 应物化 (0..3, 0..1) 共 8 个。
    loader.update(rect(0, 2));
    await waitFor(() => loader.loadedCount >= 8);
    await waitFor(() => loader.isTextured(3, 1));
    expect(loader.isTextured(0, 0)).toBe(true);
    expect(loader.isTextured(3, 0)).toBe(true);
    expect(loader.isTextured(6, 0)).toBe(false);
    expect(renderer.setTier).toHaveBeenCalledWith(0); // zoom=1 -> tier 0

    // 视口 B:右移到可见 chunk (6..7,0),缓冲 -> (4..7, 0..1);
    // 旧缓冲外 chunk (0..3) 卸载纹理但保留 tile 数据(§10.4)。
    loader.update(rect(6, 2));
    await waitFor(() => loader.isTextured(7, 0));
    await waitFor(() => !loader.isTextured(0, 0));

    expect(loader.isTextured(6, 0)).toBe(true);
    expect(loader.isTextured(0, 0)).toBe(false);
    expect(renderer.removeChunk).toHaveBeenCalledWith(0, 0);
    expect(loader.isLoaded(0, 0)).toBe(true); // tile 数据保留
    const old = loader.getChunk(0, 0);
    expect(old?.terrain[0]).toBe(1); // cx=0 填充值
    const fresh = loader.getChunk(7, 0);
    expect(fresh?.terrain[0]).toBe(71); // cx=7 填充值
    expect(loader.loadedCount).toBeGreaterThanOrEqual(12);
  });

  it("可重试错误(断线)不记失败,重新调度后可恢复", async () => {
    const renderer = makeRendererStub();
    const grid: ChunkGridInfo = { chunksX: 1, chunksY: 1, totalChunks: 1 };
    const single = new Map<string, Uint8Array>([[
      "0,0",
      wasm_encode_chunk(makeChunkJs(0, 0, 3)) as unknown as Uint8Array,
    ]]);
    const source = new MapSource(single, new Set(["0,0"])); // 首次请求模拟断线
    const loader = new ChunkLoader(source, renderer, grid);

    loader.update(rect(0, 1));
    // 等待首次失败落定(不入 failed)。
    await waitFor(() => (source.fetchCount.get("0,0") ?? 0) >= 1);
    await new Promise((r) => setTimeout(r, 20));
    expect(loader.isLoaded(0, 0)).toBe(false);

    // 重连后再次按视口调度 -> 重新请求并成功。
    loader.update(rect(0, 1));
    await waitFor(() => loader.isLoaded(0, 0));
    expect(source.fetchCount.get("0,0")).toBe(2);
    expect(loader.getChunk(0, 0)?.terrain[0]).toBe(3);
  });

  it("永久失败记入 failed,不重复请求", async () => {
    const renderer = makeRendererStub();
    const grid: ChunkGridInfo = { chunksX: 1, chunksY: 1, totalChunks: 1 };
    const source = new MapSource(new Map(), new Set(), new Set(["0,0"]));
    const loader = new ChunkLoader(source, renderer, grid);

    loader.update(rect(0, 1));
    await waitFor(() => (source.fetchCount.get("0,0") ?? 0) >= 1);
    await new Promise((r) => setTimeout(r, 20));
    loader.update(rect(0, 1)); // 再次调度不应重发
    await new Promise((r) => setTimeout(r, 20));
    expect(source.fetchCount.get("0,0")).toBe(1);
    expect(loader.isLoaded(0, 0)).toBe(false);
  });

  it("loadChunk: 无预载按需加载,并发请求共享同一次 fetch", async () => {
    const renderer = makeRendererStub();
    const grid: ChunkGridInfo = { chunksX: GRID_X, chunksY: GRID_Y, totalChunks: GRID_X * GRID_Y };
    const source = new MapSource(chunkBytes);
    const loader = new ChunkLoader(source, renderer, grid);

    const chunk = await loader.loadChunk(0, 0);
    expect(chunk?.terrain[0]).toBe(1); // cx=0 填充值
    const [a, b] = await Promise.all([loader.loadChunk(1, 0), loader.loadChunk(1, 0)]);
    expect(a).toBe(b);
    expect(a?.terrain[0]).toBe(11); // cx=1 填充值
    expect(source.fetchCount.get("1,0")).toBe(1);
  });

  it("loadChunk: 失败返回 null;可重试错误再试可成功", async () => {
    const renderer = makeRendererStub();
    const grid: ChunkGridInfo = { chunksX: 1, chunksY: 1, totalChunks: 1 };
    const failing = new MapSource(new Map(), new Set(), new Set(["0,0"]));
    const loader = new ChunkLoader(failing, renderer, grid);
    expect(await loader.loadChunk(0, 0)).toBeNull();

    const bytes = new Map<string, Uint8Array>([
      ["0,0", wasm_encode_chunk(makeChunkJs(0, 0, 5)) as unknown as Uint8Array],
    ]);
    const retryable = new MapSource(bytes, new Set(["0,0"])); // 首次模拟断线
    const loader2 = new ChunkLoader(retryable, renderer, grid);
    expect(await loader2.loadChunk(0, 0)).toBeNull(); // 本次断线
    const again = await loader2.loadChunk(0, 0); // 可重试不入 failed → 再试
    expect(again?.terrain[0]).toBe(5);
  });

  it("迷雾裁剪过滤器:未探索 chunk 不物化纹理,filter 揭示后物化(M4 性能修复)", async () => {
    const renderer = makeRendererStub();
    const grid: ChunkGridInfo = { chunksX: GRID_X, chunksY: GRID_Y, totalChunks: GRID_X * GRID_Y };
    const source = new MapSource(chunkBytes);
    const explored = new Set<string>();
    const loader = new ChunkLoader(source, renderer, { ...grid, exploredFilter: () => explored });

    loader.update(rect(0, 2));
    // tile 数据照常加载(预载不受迷雾裁剪影响)
    await waitFor(() => loader.isLoaded(0, 0));
    await waitFor(() => loader.isLoaded(3, 1));
    await new Promise((r) => setTimeout(r, 30)); // 留出窗口,若有误物化会暴露
    expect(loader.isTextured(0, 0)).toBe(false);
    expect(renderer.addChunk).not.toHaveBeenCalled();

    // 揭示 (0,0) 后再次按视口调度 → 物化
    explored.add("0,0");
    loader.update(rect(0, 2));
    await waitFor(() => loader.isTextured(0, 0));
    expect(renderer.addChunk).toHaveBeenCalled();
  });
});