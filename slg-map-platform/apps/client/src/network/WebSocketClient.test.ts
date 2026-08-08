// WebSocketClient + 模拟服务端集成测试(M4 §8:websocket_connect / websocket_chunk_request)。
// 在临时目录用 wasm_encode_chunk 构造 fixture runtime,起零依赖 WS 服务端(随机端口),
// Node 全局 WebSocket 作为传输。
import fs from "node:fs";
import { createServer } from "node:http";
import type { Server } from "node:http";
import os from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { attachMockServer } from "../../mock-server.mjs";
import type { MockServerHandle } from "../../mock-server.mjs";
import { initTestWasm, makeChunkJs, waitFor } from "../test/fixture";
import { wasm_decode_chunk, wasm_encode_chunk } from "../wasm/pkg/map_core.js";
import type { ChunkTileData, Entity } from "../wasm/map_core";
import { readChunkCoord } from "./Protocol";
import type { MapInfoPayload } from "./Protocol";
import { WebSocketClient } from "./WebSocketClient";

let runtimeDir = "";
let server: Server;
let handle: MockServerHandle;
let wsUrl = "";

beforeAll(async () => {
  await initTestWasm();

  // fixture runtime:128×64 地图,2×1 chunk;chunk(0,0) terrain 填充 1,chunk(1,0) 填充 11。
  runtimeDir = fs.mkdtempSync(path.join(os.tmpdir(), "m4-t2-ws-"));
  fs.mkdirSync(path.join(runtimeDir, "chunks"));
  const manifest = {
    format_version: 1,
    width: 128,
    height: 64,
    chunk_size: 64,
    chunks_x: 2,
    chunks_y: 1,
    chunks: [
      { cx: 0, cy: 0, file: "c0_0.bin" },
      { cx: 1, cy: 0, file: "c1_0.bin" },
    ],
  };
  fs.writeFileSync(path.join(runtimeDir, "manifest.json"), JSON.stringify(manifest));
  const writeChunk = (cx: number, file: string, fill: number): void => {
    const bytes = wasm_encode_chunk(makeChunkJs(cx, 0, fill)) as unknown as Uint8Array;
    fs.writeFileSync(path.join(runtimeDir, "chunks", file), Buffer.from(bytes));
  };
  writeChunk(0, "c0_0.bin", 1);
  writeChunk(1, "c1_0.bin", 11);

  // 实体分布:1 号在 chunk(0,0);2 号在 chunk(1,0);3 号 footprint 横跨两个 chunk。
  const entities: Entity[] = [
    { id: 1, kind: "spawn", x: 10, y: 10, footprint: [[0, 0]], owner: 0, props: {} },
    { id: 2, kind: "resource", x: 70, y: 5, footprint: [[0, 0], [1, 0]], owner: 0, props: {} },
    { id: 3, kind: "bandit", x: 60, y: 30, footprint: [[0, 0], [5, 0]], owner: 0, props: {} },
  ];
  fs.writeFileSync(path.join(runtimeDir, "entities.json"), JSON.stringify(entities));

  server = createServer();
  handle = attachMockServer(server, { path: "/ws", runtimeDir });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()));
  const addr = server.address();
  if (!addr || typeof addr === "string") {
    throw new Error("无法取得测试端口");
  }
  wsUrl = `ws://127.0.0.1:${addr.port}/ws`;
}, 30000);

afterAll(async () => {
  handle?.close();
  await new Promise<void>((resolve) => {
    if (!server) {
      resolve();
      return;
    }
    server.close(() => resolve());
  });
  if (runtimeDir) {
    fs.rmSync(runtimeDir, { recursive: true, force: true });
  }
});

describe("WebSocketClient × 模拟服务端", () => {
  it("websocket_connect:连接建立并收到 MapInfo", async () => {
    const client = new WebSocketClient(wsUrl);
    let info: MapInfoPayload | null = null;
    client.onMapInfo = (i) => {
      info = i;
    };
    client.connect(7);
    await waitFor(() => info);
    expect(info).toEqual({ width: 128, height: 64, chunksX: 2, chunksY: 1, factions: [] });
    expect(client.connectionState).toBe("connected");
    client.close();
    expect(client.connectionState).toBe("closed");
  });

  it("websocket_chunk_request:请求 chunk 后收到 ChunkData(map-core 二进制 + WASM 解码)", async () => {
    const client = new WebSocketClient(wsUrl);
    let mapInfoSeen = false;
    client.onMapInfo = () => {
      mapInfoSeen = true;
    };
    const chunks: Uint8Array[] = [];
    client.onChunkData = (b) => chunks.push(b);
    const entityBatches: unknown[][] = [];
    client.onEntityData = (e) => entityBatches.push(e);
    client.connect(1);
    await waitFor(() => mapInfoSeen);

    client.requestChunk(1, 0);
    await waitFor(() => chunks[0]);
    // ChunkData payload = map-core chunk 二进制,header 坐标可路由(§5.2)。
    expect(readChunkCoord(chunks[0])).toEqual({ cx: 1, cy: 0 });
    // WASM 解码并校验内容(fixture:terrain 填充 11、bit0 可通行)。
    const decoded = wasm_decode_chunk(chunks[0]) as unknown as ChunkTileData;
    expect(decoded.cx).toBe(1);
    expect(decoded.cy).toBe(0);
    expect(decoded.terrain.length).toBe(4096);
    expect(decoded.terrain[0]).toBe(11);
    expect(decoded.terrain[4095]).toBe(11);
    expect(decoded.flags[0] & 0x01).toBe(1);

    // AOI 过滤的 EntityData:chunk(1,0) 应含 2 号与横跨的 3 号,不含 1 号(§6.4)。
    await waitFor(() => entityBatches[0]);
    const ids = (entityBatches[0] as Entity[]).map((e) => e.id).sort((a, b) => a - b);
    expect(ids).toEqual([2, 3]);
    client.close();
  });

  it("ping/pong 心跳回显", async () => {
    const client = new WebSocketClient(wsUrl);
    const pongs: number[] = [];
    client.onPong = (ts) => pongs.push(ts);
    client.connect(1);
    await waitFor(() => client.connectionState === "connected");
    const sent = client.sendPing();
    expect(sent).not.toBeNull();
    await waitFor(() => pongs[0] !== undefined);
    expect(pongs[0]).toBe(sent);
    expect(client.rttMs).toBeGreaterThanOrEqual(0);
    client.close();
  });

  it("禁用自动重连时连接失败后进入 closed", async () => {
    // 端口 1 上无服务,连接将被拒绝。
    const client = new WebSocketClient("ws://127.0.0.1:1/ws", { reconnect: false });
    client.connect(1);
    await waitFor(() => client.connectionState === "closed");
    client.close();
  });
});