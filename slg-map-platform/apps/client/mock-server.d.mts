// mock-server.mjs 的类型投影(仅供 vite.config.ts / 测试引用)。
import type { IncomingMessage } from "node:http";
import type { Duplex } from "node:stream";

/** 结构化的 upgrade 事件源(http.Server / http2.Http2SecureServer 均满足)。 */
export interface UpgradeCapableServer {
  on(event: "upgrade", listener: (req: IncomingMessage, socket: Duplex, head: Buffer) => void): unknown;
  off(event: "upgrade", listener: (req: IncomingMessage, socket: Duplex, head: Buffer) => void): unknown;
}

export interface MockServerRuntime {
  dir: string;
  manifest: {
    width: number;
    height: number;
    chunk_size?: number;
    chunks_x: number;
    chunks_y: number;
    chunks: { cx: number; cy: number; file: string }[];
  };
  chunkSize: number;
  chunkFiles: Map<string, string>;
  entities: unknown[];
  entityRanges: unknown[];
  chunkCache: Map<string, Buffer>;
}

export interface MockServerOptions {
  /** WS 挂载路径(默认 /ws)。 */
  path?: string;
  /** runtime 数据目录(manifest.json/entities.json/chunks/)。 */
  runtimeDir?: string;
  /** 日志回调(默认静默)。 */
  log?: (msg: string) => void;
}

export interface MockServerHandle {
  close(): void;
  connectionCount(): number;
}

export declare const MSG_TYPE: Record<
  "Connect" | "RequestChunk" | "MoveCommand" | "MapInfo" | "ChunkData" | "EntityData" | "Ping" | "Pong",
  number
>;

export declare function loadRuntime(runtimeDir: string): MockServerRuntime;
export declare function entitiesForChunk(state: MockServerRuntime, cx: number, cy: number): unknown[];
export declare function attachMockServer(server: UpgradeCapableServer, options?: MockServerOptions): MockServerHandle;