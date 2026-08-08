// 二进制帧协议(M4 §5)。帧格式:[type:u8][payload_length:u16 LE][payload]。
// WebSocket 二进制帧用 ArrayBuffer(§10.3);ChunkData payload = map-core chunk
// 二进制(§5.2),EntityData payload = JSON Entity 数组(UTF-8)。

/** 消息类型(§5.2 协议表)。 */
export const MSG = {
  Connect: 0x01,
  RequestChunk: 0x02,
  MoveCommand: 0x03,
  AttackCity: 0x05,
  MapInfo: 0x10,
  ChunkData: 0x11,
  MoveResult: 0x12,
  ChunkUpdate: 0x13,
  EntityData: 0x14,
  CityCaptureResult: 0x15,
  Ping: 0xfe,
  Pong: 0xff,
} as const;

export type MessageType = (typeof MSG)[keyof typeof MSG];

/** 单帧最大 payload(u16 LE 上限)。 */
export const MAX_PAYLOAD = 0xffff;

/** 一帧解码结果。 */
export interface Frame {
  type: number;
  payload: Uint8Array;
}

/** 连接 C→S:player_id u32 LE。 */
export function encodeConnect(playerId: number): Uint8Array {
  const out = new Uint8Array(3 + 4);
  const dv = new DataView(out.buffer);
  out[0] = MSG.Connect;
  dv.setUint16(1, 4, true);
  dv.setUint32(3, playerId >>> 0, true);
  return out;
}

/** 请求 chunk C→S:cx u16 LE, cy u16 LE。 */
export function encodeRequestChunk(cx: number, cy: number): Uint8Array {
  const out = new Uint8Array(3 + 4);
  const dv = new DataView(out.buffer);
  out[0] = MSG.RequestChunk;
  dv.setUint16(1, 4, true);
  dv.setUint16(3, cx, true);
  dv.setUint16(5, cy, true);
  return out;
}

/** 行军命令 C→S:target_x u16 LE, target_y u16 LE(T3 使用)。 */
export function encodeMoveCommand(targetX: number, targetY: number): Uint8Array {
  const out = new Uint8Array(3 + 4);
  const dv = new DataView(out.buffer);
  out[0] = MSG.MoveCommand;
  dv.setUint16(1, 4, true);
  dv.setUint16(3, targetX, true);
  dv.setUint16(5, targetY, true);
  return out;
}

/** 攻城命令 C→S(M7):x u16 LE, y u16 LE, attack_power u32 LE。 */
export function encodeAttackCity(x: number, y: number, attackPower: number): Uint8Array {
  const out = new Uint8Array(3 + 8);
  const dv = new DataView(out.buffer);
  out[0] = MSG.AttackCity;
  dv.setUint16(1, 8, true);
  dv.setUint16(3, x, true);
  dv.setUint16(5, y, true);
  dv.setUint32(7, attackPower >>> 0, true);
  return out;
}

/** Ping C→S:timestamp u64 LE。 */
export function encodePing(timestampMs: number): Uint8Array {
  const out = new Uint8Array(3 + 8);
  const dv = new DataView(out.buffer);
  out[0] = MSG.Ping;
  dv.setUint16(1, 8, true);
  dv.setBigUint64(3, BigInt(Math.max(0, Math.floor(timestampMs))), true);
  return out;
}

/** S→C MapInfo payload。 */
export interface MapInfoPayload {
  width: number;
  height: number;
  chunksX: number;
  chunksY: number;
  /** M6: faction summaries. */
  factions: FactionSummaryPayload[];
}

/** M6: faction summary (parsed from MapInfo). */
export interface FactionSummaryPayload {
  id: number;
  name: string;
  color: [number, number, number];
}

/** 编码 MapInfo(模拟器/测试用)。 */
export function encodeMapInfo(info: MapInfoPayload): Uint8Array {
  let factionsSize = 2;
  for (const f of info.factions) {
    factionsSize += 7 + new TextEncoder().encode(f.name).length;
  }
  const out = new Uint8Array(3 + 8 + factionsSize);
  const dv = new DataView(out.buffer);
  out[0] = MSG.MapInfo;
  dv.setUint16(1, 8 + factionsSize, true);
  dv.setUint16(3, info.width, true);
  dv.setUint16(5, info.height, true);
  dv.setUint16(7, info.chunksX, true);
  dv.setUint16(9, info.chunksY, true);
  let off = 11;
  dv.setUint16(off, info.factions.length, true);
  off += 2;
  for (const f of info.factions) {
    dv.setUint16(off, f.id, true); off += 2;
    const nb = new TextEncoder().encode(f.name);
    dv.setUint16(off, nb.length, true); off += 2;
    out.set(nb, off); off += nb.length;
    out[off] = f.color[0]; out[off+1] = f.color[1]; out[off+2] = f.color[2]; off += 3;
  }
  return out;
}

export function decodeMapInfo(payload: Uint8Array): MapInfoPayload {
  requireLength(payload, 8, 'MapInfo');
  const dv = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
  const width = dv.getUint16(0, true);
  const height = dv.getUint16(2, true);
  const chunksX = dv.getUint16(4, true);
  const chunksY = dv.getUint16(6, true);
  const factions: FactionSummaryPayload[] = [];
  if (payload.length >= 10) {
    const count = dv.getUint16(8, true);
    let off = 10;
    for (let i = 0; i < count && off + 7 <= payload.length; i++) {
      const id = dv.getUint16(off, true); off += 2;
      const nlen = dv.getUint16(off, true); off += 2;
      if (off + nlen + 3 > payload.length) break;
      const name = new TextDecoder().decode(payload.subarray(off, off + nlen)); off += nlen;
      const color: [number, number, number] = [payload[off], payload[off+1], payload[off+2]]; off += 3;
      factions.push({ id, name, color });
    }
  }
  return { width, height, chunksX, chunksY, factions };
}

/** 编码 ChunkData 帧(payload = 完整 map-core chunk 二进制)。 */
export function encodeChunkData(chunkBinary: Uint8Array): Uint8Array {
  if (chunkBinary.length > MAX_PAYLOAD) {
    throw new Error(`ChunkData payload too large: ${chunkBinary.length}`);
  }
  const out = new Uint8Array(3 + chunkBinary.length);
  out[0] = MSG.ChunkData;
  new DataView(out.buffer).setUint16(1, chunkBinary.length, true);
  out.set(chunkBinary, 3);
  return out;
}

/** 编码 EntityData 帧(payload = JSON Entity 数组 UTF-8)。 */
export function encodeEntityData(entities: unknown): Uint8Array {
  const json = new TextEncoder().encode(JSON.stringify(entities));
  if (json.length > MAX_PAYLOAD) {
    throw new Error(`EntityData payload too large: ${json.length}`);
  }
  const out = new Uint8Array(3 + json.length);
  out[0] = MSG.EntityData;
  new DataView(out.buffer).setUint16(1, json.length, true);
  out.set(json, 3);
  return out;
}

/** 解码 EntityData payload -> Entity 数组(JSON,与 entities.json 同 schema)。 */
export function decodeEntityData<T>(payload: Uint8Array): T[] {
  const parsed: unknown = JSON.parse(new TextDecoder().decode(payload));
  if (!Array.isArray(parsed)) {
    throw new Error('EntityData payload is not a JSON array');
  }
  return parsed as T[];
}

/** S→C CityCaptureResult result 码(M7,与服务端 process_city_capture 一致)。 */
export const CITY_CAPTURE_RESULT = {
  Captured: 0,
  Defended: 1,
  AlreadyOwned: 2,
  DestroyedAndCapped: 3,
  NotCity: 4,
} as const;

/** S→C CityCaptureResult payload(M7)。 */
export interface CityCaptureResultPayload {
  entityId: number;
  /** CITY_CAPTURE_RESULT 之一。 */
  result: number;
  hp: number;
  garrison: number;
  /** 攻击结算后的归属势力 id(0=无主)。 */
  owner: number;
}

/** 解码 CityCaptureResult payload(15 字节定长)。 */
export function decodeCityCaptureResult(payload: Uint8Array): CityCaptureResultPayload {
  requireLength(payload, 15, 'CityCaptureResult');
  const dv = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
  return {
    entityId: dv.getUint32(0, true),
    result: payload[4],
    hp: dv.getUint32(5, true),
    garrison: dv.getUint32(9, true),
    owner: dv.getUint16(13, true),
  };
}

/** 编码 Pong(模拟器/测试用)。 */
export function encodePong(timestampMs: number): Uint8Array {
  const out = new Uint8Array(3 + 8);
  const dv = new DataView(out.buffer);
  out[0] = MSG.Pong;
  dv.setUint16(1, 8, true);
  dv.setBigUint64(3, BigInt(Math.max(0, Math.floor(timestampMs))), true);
  return out;
}

export function decodePong(payload: Uint8Array): number {
  requireLength(payload, 8, 'Pong');
  const dv = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
  return Number(dv.getBigUint64(0, true));
}

/**
 * 从字节流起点解析尽可能多的完整帧(§5.1)。
 * 返回已解析帧与消耗字节数;剩余字节由调用方缓冲等待后续数据。
 */
export function parseFrames(bytes: Uint8Array): { frames: Frame[]; consumed: number } {
  const frames: Frame[] = [];
  let off = 0;
  while (bytes.length - off >= 3) {
    const dv = new DataView(bytes.buffer, bytes.byteOffset + off, bytes.length - off);
    const type = bytes[off];
    const len = dv.getUint16(1, true);
    if (bytes.length - off < 3 + len) {
      break;
    }
    frames.push({ type, payload: bytes.subarray(off + 3, off + 3 + len) });
    off += 3 + len;
  }
  return { frames, consumed: off };
}

/**
 * 从 map-core chunk 二进制头部读 chunk 坐标(M0 §5.2:偏移 6/8 为 cx/cy u16 LE)。
 * 用于 ChunkData 路由:完整解码(zstd)由 WASM 负责,这里只读 header。
 */
export function readChunkCoord(chunkBinary: Uint8Array): { cx: number; cy: number } {
  requireLength(chunkBinary, 16, 'chunk binary');
  const dv = new DataView(chunkBinary.buffer, chunkBinary.byteOffset, chunkBinary.byteLength);
  return { cx: dv.getUint16(6, true), cy: dv.getUint16(8, true) };
}

function requireLength(payload: Uint8Array, min: number, what: string): void {
  if (payload.length < min) {
    throw new Error(`${what} payload too short: ${payload.length} < ${min}`);
  }
}