// 测试公共工具:WASM 初始化(Node 侧以 module_or_path 加载)、chunk fixture 构造、轮询等待。
import fs from "node:fs";
import init from "../wasm/pkg/map_core.js";

/** wasm_encode_chunk 入参投影(与 chunk_wasm.rs ChunkJs 同构)。 */
export interface ChunkJsLike {
  cx: number;
  cy: number;
  terrain: Uint8Array;
  feature: Uint8Array;
  level: Uint8Array;
  resource: Uint8Array;
  region: number[];
  elevation: Uint8Array;
  flags: Uint8Array;
}

let initPromise: Promise<unknown> | null = null;

/** Node 测试环境初始化 WASM(幂等);wasm-pack target web 产物经 module_or_path 加载。 */
export function initTestWasm(): Promise<unknown> {
  if (!initPromise) {
    const wasmBytes = fs.readFileSync(new URL("../wasm/pkg/map_core_bg.wasm", import.meta.url));
    initPromise = init({ module_or_path: new Uint8Array(wasmBytes) });
  }
  return initPromise;
}

/** 构造确定性 chunk fixture(64×64 = 4096 tile)。 */
export function makeChunkJs(cx: number, cy: number, terrainFill = 1, flags?: Uint8Array): ChunkJsLike {
  return {
    cx,
    cy,
    terrain: new Uint8Array(4096).fill(terrainFill),
    feature: new Uint8Array(4096).fill(0),
    level: new Uint8Array(4096).fill(1),
    resource: new Uint8Array(4096).fill(0),
    region: new Array<number>(4096).fill(0),
    elevation: new Uint8Array(4096).fill(10),
    flags: flags ?? new Uint8Array(4096).fill(1), // bit0=1 可通行(M4 §4.2 契约)
  };
}

/** 轮询等待条件成立(测试异步收敛用)。 */
export function waitFor<T>(
  fn: () => T | undefined | null | false,
  timeoutMs = 5000,
  intervalMs = 10,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const started = Date.now();
    const timer = setInterval(() => {
      const v = fn();
      if (v !== undefined && v !== null && v !== false) {
        clearInterval(timer);
        resolve(v);
      } else if (Date.now() - started > timeoutMs) {
        clearInterval(timer);
        reject(new Error(`waitFor 超时(${timeoutMs}ms)`));
      }
    }, intervalMs);
  });
}