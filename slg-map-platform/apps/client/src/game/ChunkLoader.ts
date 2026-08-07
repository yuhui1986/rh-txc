// chunk 流式加载(M4-T1 落地,T2 接 WebSocket,设计 §6.2)。
// 数据源抽象 ChunkDataSource:T1 为本地 runtime/ 文件,T2 起默认走 WebSocket ChunkData(0x11)。

import { CHUNK_PX, chunkKey } from "../canvas/ChunkRenderer";
import type { ChunkRenderer, TextureTier } from "../canvas/ChunkRenderer";
import type { ViewportRect } from "../canvas/ViewportController";
import { readChunkCoord } from "../network/Protocol";
import type { WebSocketClient } from "../network/WebSocketClient";
import { decodeChunk } from "../wasm/map_core";
import type { ChunkTileData, Manifest } from "../wasm/map_core";

/** §6.2:视口外扩缓冲 chunk 数。 */
export const BUFFER_CHUNKS = 2;
/** 并发抓取上限(防整图缩小时请求风暴)。 */
const MAX_CONCURRENT = 8;

/** chunk 二进制数据源抽象(依赖注入,便于测试与数据源切换)。 */
export interface ChunkDataSource {
  /** 返回完整 map-core chunk 二进制(16B header + zstd payload)。 */
  fetchChunkBinary(cx: number, cy: number): Promise<Uint8Array>;
}

/**
 * 可重试错误(传输断开等):加载器不记入 failed 集合,
 * 重连后经 update()/startPreload() 重新发起请求即可恢复。
 */
export class RetryableChunkError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "RetryableChunkError";
  }
}

/** 本地 runtime/ 数据源:M3 导出产物,经 vite dev server 的 /runtime/* 提供(T1 路径,保留备用)。 */
export class LocalRuntimeSource implements ChunkDataSource {
  private readonly fileByCoord = new Map<string, string>();

  constructor(manifest: Manifest) {
    for (const c of manifest.chunks) {
      this.fileByCoord.set(chunkKey(c.cx, c.cy), c.file);
    }
  }

  async fetchChunkBinary(cx: number, cy: number): Promise<Uint8Array> {
    const file = this.fileByCoord.get(chunkKey(cx, cy));
    if (!file) {
      throw new Error(`chunk (${cx},${cy}) 不在 manifest 中`);
    }
    const res = await fetch(`/runtime/chunks/${file}`);
    if (!res.ok) {
      throw new Error(`fetch ${file}: HTTP ${res.status}`);
    }
    return new Uint8Array(await res.arrayBuffer());
  }
}

/**
 * WebSocket 数据源(T2):fetchChunkBinary 发送 RequestChunk(0x02),
 * 由 WebSocketClient 的 ChunkData(0x11)回调按 chunk header 坐标(cx/cy,
 * M0 §5.2 偏移 6/8)路由兑现对应 Promise。连接中断时所有在途请求以
 * RetryableChunkError 拒绝,加载器不标记失败,重连后可重试。
 */
export class WebSocketChunkSource implements ChunkDataSource {
  private readonly pending = new Map<
    string,
    { resolve: (bytes: Uint8Array) => void; reject: (err: Error) => void }
  >();
  private readonly unsubscribe: () => void;

  constructor(private readonly ws: WebSocketClient) {
    this.ws.onChunkData = (bytes) => {
      let coord: { cx: number; cy: number };
      try {
        coord = readChunkCoord(bytes);
      } catch (err) {
        console.error("[WebSocketChunkSource] ChunkData 路由失败:", err);
        return;
      }
      const key = chunkKey(coord.cx, coord.cy);
      const entry = this.pending.get(key);
      if (entry) {
        this.pending.delete(key);
        entry.resolve(bytes);
      }
      // 非在途 chunk(例如重复下发):忽略。
    };
    this.unsubscribe = this.ws.addStateListener((state) => {
      if (state === "reconnecting" || state === "closed") {
        this.failAll(state);
      }
    });
  }

  fetchChunkBinary(cx: number, cy: number): Promise<Uint8Array> {
    const key = chunkKey(cx, cy);
    this.ws.requestChunk(cx, cy);
    return new Promise<Uint8Array>((resolve, reject) => {
      this.pending.set(key, { resolve, reject });
    });
  }

  /** 释放数据源(取消状态订阅;在途请求保持挂起直至连接事件处理)。 */
  dispose(): void {
    this.unsubscribe();
    this.failAll("disposed");
  }

  private failAll(reason: string): void {
    for (const [, entry] of this.pending) {
      entry.reject(new RetryableChunkError(`WebSocket ${reason},chunk 请求中断`));
    }
    this.pending.clear();
  }
}

/** 地图网格信息(ChunkLoader 不再依赖 manifest 文件清单,T2 起由 MapInfo 提供)。 */
export interface ChunkGridInfo {
  chunksX: number;
  chunksY: number;
  totalChunks: number;
}

/**
 * ChunkLoader 构造选项(M4 性能修复:可选迷雾裁剪过滤器)。
 * exploredFilter 返回需要渲染的 chunk key(含已探索 tile 的集合);
 * 返回 null = 不过滤(调试揭开迷雾时使用)。完全被不透明迷雾覆盖的
 * chunk 绘制地形纯属浪费,纹理物化与可见性均据此裁剪。
 */
export interface ChunkLoaderOptions extends ChunkGridInfo {
  exploredFilter?: () => ReadonlySet<string> | null;
}

/**
 * 视口流式加载器:
 * - 后台预载全量 tile 数据(迷雾/寻路需要,§10.4);
 * - 纹理按视口 + 缓冲区物化/卸载(卸载只释放纹理,数据保留);
 * - LOD 档位随缩放切换。
 */
export class ChunkLoader {
  /** 已加载 tile 数据(长期保留,§10.4)。 */
  private readonly data = new Map<string, ChunkTileData>();
  private readonly pending = new Set<string>();
  private readonly failed = new Set<string>();
  /** T3:loadChunk 按需加载等待者(与预载在途请求共享)。 */
  private readonly waiters = new Map<string, Array<(chunk: ChunkTileData | null) => void>>();
  /** 已物化纹理的 chunk key 集合。 */
  private readonly textured = new Set<string>();
  private currentRect: ViewportRect | null = null;
  private queue: { cx: number; cy: number }[] = [];
  private active = 0;
  private disposed = false;
  /** 数据预载进度回调。 */
  onProgress?: (loaded: number, total: number) => void;

  constructor(
    private readonly source: ChunkDataSource,
    private readonly renderer: ChunkRenderer,
    private readonly grid: ChunkLoaderOptions,
  ) {}

  get loadedCount(): number {
    return this.data.size;
  }

  get texturedCount(): number {
    return this.textured.size;
  }

  get totalChunks(): number {
    return this.grid.totalChunks;
  }

  /** 获取已加载 chunk 的 tile 数据(T3 寻路拼 flags 用)。 */
  getChunk(cx: number, cy: number): ChunkTileData | undefined {
    return this.data.get(chunkKey(cx, cy));
  }

  isLoaded(cx: number, cy: number): boolean {
    return this.data.has(chunkKey(cx, cy));
  }

  /**
   * 按需加载指定 chunk 的 tile 数据(T3 寻路拼 flags):
   * - 数据已驻留 → 直接返回;已记失败 / 已释放 → null;
   * - 否则登记等待者并触发加载(与预载在途请求共享,不重复发起);
   * - 失败时 resolve null(不 throw);可重试错误不入 failed,后续调用可再试。
   */
  loadChunk(cx: number, cy: number): Promise<ChunkTileData | null> {
    const key = chunkKey(cx, cy);
    const hit = this.data.get(key);
    if (hit) {
      return Promise.resolve(hit);
    }
    if (this.failed.has(key) || this.disposed) {
      return Promise.resolve(null);
    }
    return new Promise<ChunkTileData | null>((resolve) => {
      const list = this.waiters.get(key);
      if (list) {
        list.push(resolve);
      } else {
        this.waiters.set(key, [resolve]);
        this.loadOne(cx, cy);
      }
    });
  }

  /** 是否有已物化纹理(测试/HUD 用)。 */
  isTextured(cx: number, cy: number): boolean {
    return this.textured.has(chunkKey(cx, cy));
  }

  /** 入队全量 chunk 数据后台预载(行主序);可重入(跳过已加载/在途)。 */
  startPreload(): void {
    for (let cy = 0; cy < this.grid.chunksY; cy++) {
      for (let cx = 0; cx < this.grid.chunksX; cx++) {
        const key = chunkKey(cx, cy);
        if (!this.data.has(key) && !this.pending.has(key) && !this.failed.has(key)) {
          this.queue.push({ cx, cy });
        }
      }
    }
    this.pump();
  }

  private pump(): void {
    while (!this.disposed && this.active < MAX_CONCURRENT && this.queue.length > 0) {
      const next = this.queue.shift();
      if (next) {
        this.loadOne(next.cx, next.cy);
      }
    }
  }

  private loadOne(cx: number, cy: number): void {
    const key = chunkKey(cx, cy);
    if (this.disposed || this.data.has(key) || this.pending.has(key)) {
      return;
    }
    this.pending.add(key);
    this.active++;
    let settled: ChunkTileData | null = null;
    this.source
      .fetchChunkBinary(cx, cy)
      .then((buf) => {
        if (this.disposed) {
          return;
        }
        const decoded = decodeChunk(buf);
        this.data.set(key, decoded);
        settled = decoded;
        this.onProgress?.(this.data.size, this.totalChunks);
        if (this.isInBufferedRect(cx, cy) && this.isRevealed(key)) {
          this.materialize(decoded);
        }
      })
      .catch((err) => {
        if (!(err instanceof RetryableChunkError)) {
          this.failed.add(key);
          console.error(`[ChunkLoader] chunk ${key} 加载失败:`, err);
        }
        // 可重试错误(断线):不入 failed,等待重连后重新调度。
      })
      .finally(() => {
        // 先清 pending 再唤醒等待者:保证等待者立即发起的后续
        // loadChunk/loadOne 不会因 pending 残留被拦截(微任务时序竞态)。
        this.pending.delete(key);
        this.active--;
        this.settleWaiters(key, settled);
        this.pump();
      });
  }

  /** 迷雾裁剪判定(M4 性能修复):过滤器缺省/返回 null → 全部可见。 */
  private isRevealed(key: string): boolean {
    const filter = this.grid.exploredFilter?.();
    return !filter || filter.has(key);
  }

  private isInBufferedRect(cx: number, cy: number): boolean {
    if (!this.currentRect) {
      return false;
    }
    const r = this.bufferedChunkRange(this.currentRect);
    return cx >= r.cx0 && cx <= r.cx1 && cy >= r.cy0 && cy <= r.cy1;
  }

  /** 视口 + 缓冲区覆盖的 chunk 坐标范围(clamp 到地图范围)。 */
  private bufferedChunkRange(rect: ViewportRect): { cx0: number; cy0: number; cx1: number; cy1: number } {
    const cx0 = Math.max(0, Math.floor(rect.x / CHUNK_PX) - BUFFER_CHUNKS);
    const cy0 = Math.max(0, Math.floor(rect.y / CHUNK_PX) - BUFFER_CHUNKS);
    const cx1 = Math.min(this.grid.chunksX - 1, Math.floor((rect.x + rect.w) / CHUNK_PX) + BUFFER_CHUNKS);
    const cy1 = Math.min(this.grid.chunksY - 1, Math.floor((rect.y + rect.h) / CHUNK_PX) + BUFFER_CHUNKS);
    return { cx0, cy0, cx1, cy1 };
  }

  private materialize(chunk: ChunkTileData): void {
    if (this.disposed) {
      return;
    }
    const key = chunkKey(chunk.cx, chunk.cy);
    if (this.textured.has(key)) {
      return;
    }
    this.renderer.addChunk(chunk);
    this.textured.add(key);
  }

  /** 视口变化:切 LOD、补齐纹理、卸载缓冲区外纹理、可见性裁剪(§6.2)。 */
  update(rect: ViewportRect): void {
    if (this.disposed) {
      return;
    }
    this.currentRect = rect;
    const tier: TextureTier = rect.zoom < 0.45 ? 1 : 0;
    this.renderer.setTier(tier);

    const range = this.bufferedChunkRange(rect);
    const needed = new Set<string>();
    for (let cy = range.cy0; cy <= range.cy1; cy++) {
      for (let cx = range.cx0; cx <= range.cx1; cx++) {
        const key = chunkKey(cx, cy);
        needed.add(key);
        const chunk = this.data.get(key);
        if (chunk && this.isRevealed(key)) {
          this.materialize(chunk);
        } else if (!this.pending.has(key) && !this.failed.has(key)) {
          // 预载尚未轮到:插队优先加载视口内 chunk。
          this.loadOne(cx, cy);
        }
      }
    }

    // 卸载缓冲区外的纹理(tile 数据保留,§10.4)。
    for (const key of [...this.textured]) {
      if (!needed.has(key) || !this.isRevealed(key)) {
        const [cx, cy] = key.split(",").map(Number);
        this.renderer.removeChunk(cx, cy);
        this.textured.delete(key);
      }
    }

    // 可见性裁剪:只绘制可见(不含缓冲)chunk。
    const vx0 = Math.max(0, Math.floor(rect.x / CHUNK_PX));
    const vy0 = Math.max(0, Math.floor(rect.y / CHUNK_PX));
    const vx1 = Math.min(this.grid.chunksX - 1, Math.floor((rect.x + rect.w) / CHUNK_PX));
    const vy1 = Math.min(this.grid.chunksY - 1, Math.floor((rect.y + rect.h) / CHUNK_PX));
    const visibleKeys = new Set<string>();
    for (let cy = vy0; cy <= vy1; cy++) {
      for (let cx = vx0; cx <= vx1; cx++) {
        const vkey = chunkKey(cx, cy);
        if (this.isRevealed(vkey)) {
          visibleKeys.add(vkey);
        }
      }
    }
    this.renderer.applyCulling(visibleKeys);
  }

  dispose(): void {
    this.disposed = true;
    this.queue = [];
    for (const key of [...this.waiters.keys()]) {
      this.settleWaiters(key, null);
    }
  }

  /** 唤醒 loadChunk 等待者(数据或 null)。 */
  private settleWaiters(key: string, value: ChunkTileData | null): void {
    const list = this.waiters.get(key);
    if (!list) {
      return;
    }
    this.waiters.delete(key);
    for (const resolve of list) {
      resolve(value);
    }
  }
}