// M4-T2 开发期 WebSocket 模拟器(设计 §5):零依赖最小 RFC6455 服务端。
// 不引入 'ws' 依赖(白名单外),手写握手/帧解析,仅覆盖一期所需:
//   - Connect(0x01)   -> MapInfo(0x10)(manifest.json 尺寸)
//   - RequestChunk(0x02) -> ChunkData(0x11,map-core chunk 二进制原样转发)
//                           + EntityData(0x14,JSON Entity 数组,按 chunk AOI 过滤)
//   - Ping(0xFE)      -> Pong(0xFF)(时间戳原样回显)
//   - MoveCommand(0x03)  -> 仅记录日志(T3 处理)
// 用法:
//   库模式:import { attachMockServer } from "./mock-server.mjs";挂载到任意 http server(测试/vite 插件)。
//   独立模式:node mock-server.mjs [port] [runtimeDir]。

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/** 消息类型(§5.2 协议表)。 */
export const MSG_TYPE = {
  Connect: 0x01,
  RequestChunk: 0x02,
  MoveCommand: 0x03,
  MapInfo: 0x10,
  ChunkData: 0x11,
  EntityData: 0x14,
  Ping: 0xfe,
  Pong: 0xff,
};

function defaultRuntimeDir() {
  return join(dirname(fileURLToPath(import.meta.url)), "../../target/runtime");
}

/** 加载 runtime 数据(manifest/entities)并预计算实体 AOI chunk 覆盖范围。 */
export function loadRuntime(runtimeDir) {
  const dir = resolve(runtimeDir);
  const manifest = JSON.parse(readFileSync(join(dir, "manifest.json"), "utf8"));
  const chunkSize = manifest.chunk_size ?? 64;
  const chunkFiles = new Map(); // "cx,cy" -> file
  for (const c of manifest.chunks ?? []) {
    chunkFiles.set(`${c.cx},${c.cy}`, c.file);
  }
  const entitiesRaw = JSON.parse(readFileSync(join(dir, "entities.json"), "utf8"));
  const entities = Array.isArray(entitiesRaw) ? entitiesRaw : (entitiesRaw.entities ?? []);
  // 实体 footprint 覆盖的 chunk 范围(AOI 过滤用)。
  const entityRanges = entities.map((e) => {
    let minX = e.x;
    let maxX = e.x;
    let minY = e.y;
    let maxY = e.y;
    for (const [dx, dy] of e.footprint ?? []) {
      minX = Math.min(minX, e.x + dx);
      maxX = Math.max(maxX, e.x + dx);
      minY = Math.min(minY, e.y + dy);
      maxY = Math.max(maxY, e.y + dy);
    }
    return {
      entity: e,
      cx0: Math.floor(minX / chunkSize),
      cx1: Math.floor(maxX / chunkSize),
      cy0: Math.floor(minY / chunkSize),
      cy1: Math.floor(maxY / chunkSize),
    };
  });
  return { dir, manifest, chunkSize, chunkFiles, entities, entityRanges, chunkCache: new Map() };
}

/** 读取 chunk 二进制(带内存缓存)。 */
function readChunkBinary(state, file) {
  let bytes = state.chunkCache.get(file);
  if (!bytes) {
    bytes = readFileSync(join(state.dir, "chunks", file));
    state.chunkCache.set(file, bytes);
  }
  return bytes;
}

/** AOI 过滤:覆盖 (cx,cy) 的实体(§6.4 运行时更新)。 */
export function entitiesForChunk(state, cx, cy) {
  return state.entityRanges
    .filter((r) => cx >= r.cx0 && cx <= r.cx1 && cy >= r.cy0 && cy <= r.cy1)
    .map((r) => r.entity);
}

// ---- RFC6455 帧 ----

/** 尝试从 buf 头部解析一个完整帧;不足返回 null。客户端帧必须带 mask。 */
function tryParseFrame(buf) {
  if (buf.length < 2) return null;
  const fin = (buf[0] & 0x80) !== 0;
  const opcode = buf[0] & 0x0f;
  const masked = (buf[1] & 0x80) !== 0;
  let len = buf[1] & 0x7f;
  let off = 2;
  if (len === 126) {
    if (buf.length < off + 2) return null;
    len = buf.readUInt16BE(off);
    off += 2;
  } else if (len === 127) {
    if (buf.length < off + 8) return null;
    const hi = buf.readUInt32BE(off);
    const lo = buf.readUInt32BE(off + 4);
    if (hi !== 0) return null; // 不支持 >4GB 帧
    len = lo;
    off += 8;
  }
  let maskKey = null;
  if (masked) {
    if (buf.length < off + 4) return null;
    maskKey = buf.subarray(off, off + 4);
    off += 4;
  }
  if (buf.length < off + len) return null;
  let payload = buf.subarray(off, off + len);
  if (maskKey) {
    const unmasked = Buffer.allocUnsafe(len);
    for (let i = 0; i < len; i++) {
      unmasked[i] = payload[i] ^ maskKey[i & 3];
    }
    payload = unmasked;
  }
  return { fin, opcode, payload, total: off + len };
}

/** 构造服务端→客户端帧(不掩码)。 */
function buildFrame(opcode, payload) {
  const len = payload.length;
  let header;
  if (len < 126) {
    header = Buffer.alloc(2);
    header[1] = len;
  } else if (len < 65536) {
    header = Buffer.alloc(4);
    header[1] = 126;
    header.writeUInt16BE(len, 2);
  } else {
    header = Buffer.alloc(10);
    header[1] = 127;
    header.writeUInt32BE(0, 2);
    header.writeUInt32BE(len, 6);
  }
  header[0] = 0x80 | opcode;
  return Buffer.concat([header, payload]);
}

function sendFrame(socket, opcode, payload) {
  if (!socket.destroyed) {
    socket.write(buildFrame(opcode, payload));
  }
}

/** 解析 M4 §5.1 应用帧:[type:u8][len:u16 LE][payload]。 */
function* parseProtocolFrames(msg) {
  let off = 0;
  while (off + 3 <= msg.length) {
    const type = msg[off];
    const len = msg.readUInt16LE(off + 1);
    if (off + 3 + len > msg.length) break;
    yield { type, payload: msg.subarray(off + 3, off + 3 + len) };
    off += 3 + len;
  }
}

/** 应用层消息分派(§5.3)。 */
function handleMessage(socket, state, log, msg) {
  for (const frame of parseProtocolFrames(msg)) {
    switch (frame.type) {
      case MSG_TYPE.Connect: {
        const playerId = frame.payload.length >= 4 ? frame.payload.readUInt32LE(0) : 0;
        log(`Connect player_id=${playerId}`);
        const m = state.manifest;
        const payload = Buffer.alloc(8);
        payload.writeUInt16LE(m.width, 0);
        payload.writeUInt16LE(m.height, 2);
        payload.writeUInt16LE(m.chunks_x, 4);
        payload.writeUInt16LE(m.chunks_y, 6);
        sendFrame(socket, 0x2, Buffer.concat([Buffer.from([MSG_TYPE.MapInfo]), u16le(payload.length), payload]));
        break;
      }
      case MSG_TYPE.RequestChunk: {
        const cx = frame.payload.readUInt16LE(0);
        const cy = frame.payload.readUInt16LE(2);
        const file = state.chunkFiles.get(`${cx},${cy}`);
        if (!file) {
          log(`RequestChunk(${cx},${cy}) 不存在`);
          break;
        }
        const chunk = readChunkBinary(state, file);
        const head = Buffer.alloc(3);
        head[0] = MSG_TYPE.ChunkData;
        head.writeUInt16LE(chunk.length, 1);
        sendFrame(socket, 0x2, Buffer.concat([head, chunk]));
        const ents = entitiesForChunk(state, cx, cy);
        const json = Buffer.from(JSON.stringify(ents), "utf8");
        const entHead = Buffer.alloc(3);
        entHead[0] = MSG_TYPE.EntityData;
        entHead.writeUInt16LE(json.length, 1);
        sendFrame(socket, 0x2, Buffer.concat([entHead, json]));
        log(`RequestChunk(${cx},${cy}) -> ${file} + ${ents.length} 实体`);
        break;
      }
      case MSG_TYPE.MoveCommand: {
        const x = frame.payload.readUInt16LE(0);
        const y = frame.payload.readUInt16LE(2);
        log(`MoveCommand(${x},${y})(T3 处理,模拟器忽略)`);
        break;
      }
      case MSG_TYPE.Ping: {
        sendFrame(socket, 0x2, Buffer.concat([Buffer.from([MSG_TYPE.Pong]), u16le(frame.payload.length), frame.payload]));
        break;
      }
      default:
        log(`未知消息类型 0x${frame.type.toString(16)},忽略`);
        break;
    }
  }
}

function u16le(n) {
  const b = Buffer.alloc(2);
  b.writeUInt16LE(n, 0);
  return b;
}

/** 处理一条已握手的 WS 连接。 */
function handleConnection(socket, state, log) {
  let buf = Buffer.alloc(0);
  let fragments = [];
  let fragOpcode = 0;
  socket.on("data", (chunk) => {
    buf = Buffer.concat([buf, chunk]);
    for (;;) {
      const frame = tryParseFrame(buf);
      if (!frame) break;
      buf = buf.subarray(frame.total);
      const { fin, opcode, payload } = frame;
      if (opcode === 0x8) {
        // Close:回显后断开。
        sendFrame(socket, 0x8, payload.subarray(0, Math.min(2, payload.length)));
        socket.end();
        return;
      }
      if (opcode === 0x9) {
        sendFrame(socket, 0xa, payload); // WS 层 ping -> pong
        continue;
      }
      if (opcode === 0xa) continue; // WS 层 pong:忽略
      if (opcode !== 0x0) {
        fragments = [];
        fragOpcode = opcode;
      }
      fragments.push(payload);
      if (fin) {
        const msg = Buffer.concat(fragments);
        fragments = [];
        if (fragOpcode === 0x2) {
          handleMessage(socket, state, log, msg);
        } else {
          log(`忽略非二进制 WS 帧 opcode=0x${fragOpcode.toString(16)}`);
        }
      }
    }
  });
  socket.on("error", () => {
    /* 连接错误静默,交给 close 清理 */
  });
}

/**
 * 把模拟服务端挂载到已有 http server 的 upgrade 事件。
 * @param {import("node:http").Server} httpServer
 * @param {{ path?: string; runtimeDir?: string; log?: (msg: string) => void }} options
 * @returns {{ close: () => void; connectionCount: () => number }}
 */
export function attachMockServer(httpServer, options = {}) {
  const path = options.path ?? "/ws";
  const log = options.log ?? (() => {});
  const state = loadRuntime(options.runtimeDir ?? defaultRuntimeDir());
  log(`runtime 就绪:${state.manifest.width}×${state.manifest.height},${state.chunkFiles.size} chunks,${state.entities.length} 实体`);
  const sockets = new Set();

  const onUpgrade = (req, socket, head) => {
    let pathname;
    try {
      pathname = new URL(req.url ?? "/", "http://localhost").pathname;
    } catch {
      socket.destroy();
      return;
    }
    if (pathname !== path) {
      return; // 非本服务路径(如 vite HMR),交给其他 upgrade 监听器
    }
    const key = req.headers["sec-websocket-key"];
    const upgrade = String(req.headers["upgrade"] ?? "").toLowerCase();
    if (upgrade !== "websocket" || !key) {
      socket.write("HTTP/1.1 400 Bad Request\r\n\r\n");
      socket.destroy();
      return;
    }
    const accept = createHash("sha1").update(key + WS_GUID).digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\n" +
        "Upgrade: websocket\r\n" +
        "Connection: Upgrade\r\n" +
        `Sec-WebSocket-Accept: ${accept}\r\n` +
        "\r\n",
    );
    socket.setTimeout(0);
    socket.setNoDelay(true);
    sockets.add(socket);
    if (head && head.length > 0) {
      socket.unshift(head);
    }
    log("客户端已连接");
    handleConnection(socket, state, log);
    socket.on("close", () => {
      sockets.delete(socket);
      log("客户端断开");
    });
  };

  httpServer.on("upgrade", onUpgrade);
  return {
    close() {
      httpServer.off("upgrade", onUpgrade);
      for (const s of sockets) {
        s.destroy();
      }
      sockets.clear();
    },
    connectionCount() {
      return sockets.size;
    },
  };
}

// ---- 独立运行模式 ----
const isMain =
  process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const port = Number(process.argv[2] ?? 5174);
  const runtimeDir = process.argv[3] ?? defaultRuntimeDir();
  const server = createServer();
  attachMockServer(server, { path: "/ws", runtimeDir, log: (m) => console.log(`[mock-server] ${m}`) });
  server.listen(port, () => {
    console.log(`[mock-server] 监听 ws://localhost:${port}/ws(runtime: ${resolve(runtimeDir)})`);
  });
}