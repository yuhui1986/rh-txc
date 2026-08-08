// WASM 模块入口(设计 §3/§4.3):重导出 wasm-pack 产物(src/wasm/pkg/,已 .gitignore),
// 提供幂等异步初始化与类型投影。产物由 scripts/build_wasm.ps1 生成。
import init, { wasm_decode_chunk } from "./pkg/map_core.js";

export * from "./pkg/map_core.js";

/** chunk tile 数据投影(与 chunk_wasm.rs 的 ChunkJs 同构;见设计 §4.2)。 */
export interface ChunkTileData {
  cx: number;
  cy: number;
  /** 地形 id,行主序 64×64。 */
  terrain: Uint8Array;
  feature: Uint8Array;
  level: Uint8Array;
  resource: Uint8Array;
  /** 区划 id(serde-wasm-bindgen 将 Vec<u16> 序列化为 JS number 数组)。 */
  region: number[];
  elevation: Uint8Array;
  /** 通行标记,bit0=1 可通行。 */
  flags: Uint8Array;
}

/** 运行时清单(与 map-core export Manifest 同构)。 */
export interface ManifestChunkEntry {
  cx: number;
  cy: number;
  file: string;
}

export interface Manifest {
  format_version: number;
  width: number;
  height: number;
  chunk_size: number;
  chunks_x: number;
  chunks_y: number;
  chunks: ManifestChunkEntry[];
  generated_at?: string;
  generator_seed?: number;
}

/** 实体类型(map-core EntityKind,snake_case 线格式;M7 新增 4 种城池等级)。 */
export type EntityKind =
  | "main_city"
  | "sub_city"
  | "npc_city"
  | "pass"
  | "ferry"
  | "bandit"
  | "resource"
  | "spawn"
  | "county"
  | "prefecture"
  | "state_capital"
  | "luoyang";

/** 实体(与 map-core entity.rs Entity 同构)。 */
export interface Entity {
  id: number;
  kind: EntityKind;
  x: number;
  y: number;
  footprint: [number, number][];
  owner: number;
  props: Record<string, string>;
}

let ready: ReturnType<typeof init> | null = null;

/** 初始化 WASM 模块(幂等);调用任何导出函数前必须 await。 */
export function initWasm(): ReturnType<typeof init> {
  if (!ready) {
    ready = init();
  }
  return ready;
}

/** 解码 chunk 二进制(16B header + zstd payload)-> tile 数据(类型化包装)。 */
export function decodeChunk(bytes: Uint8Array): ChunkTileData {
  return wasm_decode_chunk(bytes) as ChunkTileData;
}