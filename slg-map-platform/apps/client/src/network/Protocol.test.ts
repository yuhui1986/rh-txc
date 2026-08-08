// Protocol 单元测试(M4 §5.1/§5.2):帧编解码往返、流式解析、chunk 坐标路由。
import { describe, expect, it } from "vitest";
import {
  MSG,
  decodeEntityData,
  decodeMapInfo,
  decodePong,
  encodeChunkData,
  encodeConnect,
  encodeEntityData,
  encodeMapInfo,
  encodeMoveCommand,
  encodePing,
  encodePong,
  encodeRequestChunk,
  parseFrames,
  readChunkCoord,
} from "./Protocol";

/** 构造伪 chunk 二进制(16B header,cx/cy 位于偏移 6/8,M0 §5.2)。 */
function fakeChunkBinary(cx: number, cy: number): Uint8Array {
  const b = new Uint8Array(20);
  const dv = new DataView(b.buffer);
  b.set([0x4d, 0x41, 0x50, 0x43], 0); // "MAPC"
  dv.setUint16(4, 1, true);
  dv.setUint16(6, cx, true);
  dv.setUint16(8, cy, true);
  return b;
}

describe("Protocol 帧编解码", () => {
  it("Connect 往返:player_id u32 LE", () => {
    const { frames, consumed } = parseFrames(encodeConnect(0xaabbccdd));
    expect(consumed).toBe(7);
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.Connect);
    expect(new DataView(frames[0].payload.buffer, frames[0].payload.byteOffset).getUint32(0, true)).toBe(0xaabbccdd);
  });

  it("RequestChunk 往返:cx/cy u16 LE", () => {
    const { frames } = parseFrames(encodeRequestChunk(32, 24));
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.RequestChunk);
    const dv = new DataView(frames[0].payload.buffer, frames[0].payload.byteOffset);
    expect(dv.getUint16(0, true)).toBe(32);
    expect(dv.getUint16(2, true)).toBe(24);
  });

  it("MoveCommand 往返:target_x/target_y u16 LE", () => {
    const { frames } = parseFrames(encodeMoveCommand(1000, 2000));
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.MoveCommand);
    const dv = new DataView(frames[0].payload.buffer, frames[0].payload.byteOffset);
    expect(dv.getUint16(0, true)).toBe(1000);
    expect(dv.getUint16(2, true)).toBe(2000);
  });

  it("MapInfo 往返:width/height/chunks_x/chunks_y", () => {
    const info = { width: 2048, height: 1536, chunksX: 32, chunksY: 24, factions: [] };
    const { frames } = parseFrames(encodeMapInfo(info));
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.MapInfo);
    expect(decodeMapInfo(frames[0].payload)).toEqual(info);
  });

  it("Ping/Pong 往返:timestamp u64 LE", () => {
    const ts = 1754500000123;
    const { frames } = parseFrames(encodePing(ts));
    expect(frames[0].type).toBe(MSG.Ping);
    const pong = parseFrames(encodePong(ts)).frames[0];
    expect(pong.type).toBe(MSG.Pong);
    expect(decodePong(pong.payload)).toBe(ts);
  });

  it("ChunkData 往返:payload 为完整 map-core chunk 二进制,readChunkCoord 可路由", () => {
    const chunk = fakeChunkBinary(5, 9);
    const { frames } = parseFrames(encodeChunkData(chunk));
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.ChunkData);
    expect(frames[0].payload).toEqual(chunk);
    expect(readChunkCoord(frames[0].payload)).toEqual({ cx: 5, cy: 9 });
  });

  it("EntityData 往返:JSON Entity 数组", () => {
    const entities = [
      { id: 1, kind: "spawn", x: 10, y: 10, footprint: [[0, 0]], owner: 0, props: {} },
      { id: 2, kind: "bandit", x: 70, y: 5, footprint: [[0, 0], [1, 0]], owner: 3, props: { name: "黑山" } },
    ];
    const { frames } = parseFrames(encodeEntityData(entities));
    expect(frames).toHaveLength(1);
    expect(frames[0].type).toBe(MSG.EntityData);
    expect(decodeEntityData(frames[0].payload)).toEqual(entities);
  });
});

describe("parseFrames 流式解析", () => {
  it("空缓冲返回 0 帧", () => {
    expect(parseFrames(new Uint8Array(0))).toEqual({ frames: [], consumed: 0 });
  });

  it("多帧连续解析 + 不完整尾帧保留", () => {
    const f1 = encodeRequestChunk(1, 2);
    const f2 = encodePing(42);
    const f3 = encodeMoveCommand(7, 8);
    // 拼接两帧完整 + 第三帧截断(仅头 3 字节 + 部分 payload)。
    const stream = new Uint8Array(f1.length + f2.length + 4);
    stream.set(f1, 0);
    stream.set(f2, f1.length);
    stream.set(f3.subarray(0, 4), f1.length + f2.length);

    const r1 = parseFrames(stream);
    expect(r1.frames.map((f) => f.type)).toEqual([MSG.RequestChunk, MSG.Ping]);
    expect(r1.consumed).toBe(f1.length + f2.length);

    // 补齐剩余字节后可解析第三帧。
    const rest = new Uint8Array(stream.length - r1.consumed + (f3.length - 4));
    rest.set(stream.subarray(r1.consumed), 0);
    rest.set(f3.subarray(4), stream.length - r1.consumed);
    const r2 = parseFrames(rest);
    expect(r2.frames).toHaveLength(1);
    expect(r2.frames[0].type).toBe(MSG.MoveCommand);
    expect(r2.consumed).toBe(rest.length);
  });

  it("长度字段超过剩余字节时等待后续数据", () => {
    const frame = encodeMapInfo({ width: 1, height: 2, chunksX: 3, chunksY: 4, factions: [] });
    const partial = frame.subarray(0, 5); // type + len + 2 字节 payload
    const { frames, consumed } = parseFrames(partial);
    expect(frames).toHaveLength(0);
    expect(consumed).toBe(0);
  });
});

describe("readChunkCoord", () => {
  it("短于 16 字节抛错", () => {
    expect(() => readChunkCoord(new Uint8Array(10))).toThrow(/too short/);
  });

  it("支持带 byteOffset 的视图", () => {
    const chunk = fakeChunkBinary(31, 23);
    const wrapped = new Uint8Array(chunk.length + 8);
    wrapped.set(chunk, 8);
    const view = wrapped.subarray(8);
    expect(readChunkCoord(view)).toEqual({ cx: 31, cy: 23 });
  });
});