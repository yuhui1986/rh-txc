// WebSocket 连接管理(M4-T2,设计 §5):连接建立、二进制帧收发、自动重连、心跳保活。
// 传输实现可注入(默认 globalThis.WebSocket,浏览器与 Node 22+ 全局可用),便于测试替换。
// 消息分派:MapInfo(0x10)/ChunkData(0x11)/EntityData(0x14)/Pong(0xFF);
// MoveResult(0x12)透传原始 payload 供 T3 解析;
// CityCaptureResult(0x15)为 M7 攻城结算回调。

import {
  MSG,
  decodeCityCaptureResult,
  decodeEntityData,
  decodeMapInfo,
  decodePong,
  encodeAttackCity,
  encodeConnect,
  encodeMoveCommand,
  encodePing,
  encodeRequestChunk,
  parseFrames,
} from "./Protocol";
import type { CityCaptureResultPayload, Frame, MapInfoPayload } from "./Protocol";

/** 连接状态机。 */
export type ConnectionState = "idle" | "connecting" | "connected" | "reconnecting" | "closed";

/** 最小 WebSocket 传输抽象(与浏览器 WebSocket 属性接口一致)。 */
export interface WebSocketLike {
  binaryType: string;
  readyState: number;
  send(data: ArrayBuffer | ArrayBufferView): void;
  close(code?: number, reason?: string): void;
  onopen: ((ev?: unknown) => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: ((ev?: unknown) => void) | null;
  onerror: ((ev?: unknown) => void) | null;
}

export type WebSocketCtor = new (url: string) => WebSocketLike;

const OPEN = 1; // WebSocket.OPEN

export interface WebSocketClientOptions {
  /** 传输实现注入点(测试可替换);默认 globalThis.WebSocket。 */
  webSocketCtor?: WebSocketCtor;
  /** 是否自动重连(默认 true)。 */
  reconnect?: boolean;
  /** 重连基础延迟 ms,逐次翻倍(默认 500)。 */
  reconnectBaseDelayMs?: number;
  /** 重连最大延迟 ms(默认 8000)。 */
  reconnectMaxDelayMs?: number;
  /** 心跳间隔 ms(默认 15000;<=0 关闭)。 */
  pingIntervalMs?: number;
}

/**
 * §5.3 连接流程的客户端侧:connect() 建立连接后自动发送 Connect(player_id);
 * 服务端回 MapInfo,之后由 ChunkLoader 通过 requestChunk 拉取可见 chunk。
 * 断线后按指数退避自动重连并重发 Connect(一期迷雾重置为 Hidden,见 §6.3 已知限制)。
 */
export class WebSocketClient {
  /** S→C MapInfo。 */
  onMapInfo?: (info: MapInfoPayload) => void;
  /** S→C ChunkData:payload 为完整 map-core chunk 二进制(解码交给调用方 WASM)。 */
  onChunkData?: (chunkBinary: Uint8Array) => void;
  /** S→C EntityData:JSON Entity 数组(与 entities.json 同 schema)。 */
  onEntityData?: (entities: unknown[]) => void;
  /** S→C Pong:回显的客户端时间戳 ms。 */
  onPong?: (timestampMs: number) => void;
  /** S→C MoveResult(T3 使用):原始 payload。 */
  onMoveResult?: (payload: Uint8Array) => void;
  /** M6: ChunkUpdate tile增量更新。 */
  onChunkUpdate?: (cx: number, cy: number, tileData: Uint8Array) => void;
  /** M7: CityCaptureResult 攻城结算。 */
  onCityCaptureResult?: (result: CityCaptureResultPayload) => void;
  /** 传输/协议错误。 */
  onError?: (err: Error) => void;

  private socket: WebSocketLike | null = null;
  private buffer = new Uint8Array(0);
  private state: ConnectionState = "idle";
  private readonly stateListeners = new Set<(s: ConnectionState) => void>();
  private manualClose = false;
  private reconnectAttempts = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private playerId = 1;
  private lastRttMs: number | null = null;

  private readonly ctor: WebSocketCtor;
  private readonly opts: Required<
    Pick<WebSocketClientOptions, "reconnect" | "reconnectBaseDelayMs" | "reconnectMaxDelayMs" | "pingIntervalMs">
  >;

  constructor(
    readonly url: string,
    options: WebSocketClientOptions = {},
  ) {
    const globalCtor = (globalThis as { WebSocket?: WebSocketCtor }).WebSocket;
    const ctor = options.webSocketCtor ?? globalCtor;
    if (!ctor) {
      throw new Error("WebSocketClient: 运行环境没有全局 WebSocket,且未注入 webSocketCtor");
    }
    this.ctor = ctor;
    this.opts = {
      reconnect: options.reconnect ?? true,
      reconnectBaseDelayMs: options.reconnectBaseDelayMs ?? 500,
      reconnectMaxDelayMs: options.reconnectMaxDelayMs ?? 8000,
      pingIntervalMs: options.pingIntervalMs ?? 15000,
    };
  }

  get connectionState(): ConnectionState {
    return this.state;
  }

  /** 最近一次 Ping/Pong 往返时延(未测得为 null)。 */
  get rttMs(): number | null {
    return this.lastRttMs;
  }

  /** 订阅状态变化;返回取消订阅函数。 */
  addStateListener(fn: (s: ConnectionState) => void): () => void {
    this.stateListeners.add(fn);
    return () => {
      this.stateListeners.delete(fn);
    };
  }

  /** 建立连接并发送 Connect(player_id)。重复调用幂等(已有活动连接时忽略)。 */
  connect(playerId = 1): void {
    this.playerId = playerId;
    this.manualClose = false;
    if (this.socket || this.reconnectTimer) {
      return;
    }
    this.open();
  }

  /** 手动关闭:停止重连与心跳。 */
  close(): void {
    this.manualClose = true;
    this.clearTimers();
    if (this.socket) {
      const s = this.socket;
      this.socket = null;
      s.onclose = null; // 避免触发重连分支
      try {
        s.close(1000, "client close");
      } catch {
        // 忽略关闭时的传输错误
      }
    }
    this.setState("closed");
  }

  /** 请求 chunk(§5.2 RequestChunk)。 */
  requestChunk(cx: number, cy: number): void {
    this.sendFrame(encodeRequestChunk(cx, cy));
  }

  /** 行军命令(§5.2 MoveCommand,T3 使用)。 */
  sendMoveCommand(targetX: number, targetY: number): void {
    this.sendFrame(encodeMoveCommand(targetX, targetY));
  }

  /** M7 攻城命令(AttackCity 0x05):结算经 onCityCaptureResult 回调。 */
  sendAttackCity(x: number, y: number, attackPower: number): void {
    this.sendFrame(encodeAttackCity(x, y, attackPower));
  }

  /** 发送心跳 Ping;返回回显时间戳(服务端原样回 Pong)。 */
  sendPing(): number | null {
    if (this.state !== "connected") {
      return null;
    }
    const ts = Date.now();
    this.sendFrame(encodePing(ts));
    return ts;
  }

  // ---- 内部 ----

  private setState(next: ConnectionState): void {
    if (this.state === next) {
      return;
    }
    this.state = next;
    for (const fn of this.stateListeners) {
      try {
        fn(next);
      } catch (err) {
        console.error("[WebSocketClient] state listener error:", err);
      }
    }
  }

  private open(): void {
    this.setState("connecting");
    this.buffer = new Uint8Array(0);
    let socket: WebSocketLike;
    try {
      socket = new this.ctor(this.url);
    } catch (err) {
      this.handleError(err instanceof Error ? err : new Error(String(err)));
      this.handleDisconnect();
      return;
    }
    socket.binaryType = "arraybuffer"; // §10.3 二进制帧
    socket.onopen = () => {
      this.reconnectAttempts = 0;
      this.setState("connected");
      this.sendFrame(encodeConnect(this.playerId)); // §5.3 首帧
      this.startPing();
    };
    socket.onmessage = (ev) => {
      this.handleIncoming(ev.data);
    };
    socket.onclose = () => {
      this.stopPing();
      if (this.socket === socket) {
        this.socket = null;
        this.handleDisconnect();
      }
    };
    socket.onerror = () => {
      // 错误细节不可靠;统一走 onclose 流程。
    };
    this.socket = socket;
  }

  private handleDisconnect(): void {
    this.stopPing();
    if (this.manualClose) {
      this.setState("closed");
      return;
    }
    if (!this.opts.reconnect) {
      this.setState("closed");
      return;
    }
    this.setState("reconnecting");
    const delay = Math.min(
      this.opts.reconnectMaxDelayMs,
      this.opts.reconnectBaseDelayMs * 2 ** this.reconnectAttempts,
    );
    this.reconnectAttempts++;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (!this.manualClose) {
        this.open();
      }
    }, delay);
  }

  private handleIncoming(data: unknown): void {
    let bytes: Uint8Array;
    if (data instanceof ArrayBuffer) {
      bytes = new Uint8Array(data);
    } else if (ArrayBuffer.isView(data)) {
      bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    } else {
      this.handleError(new Error(`非二进制 WebSocket 消息: ${typeof data}`));
      return;
    }
    // 追加到缓冲,解析尽可能多的完整帧(§5.1)。
    const merged = new Uint8Array(this.buffer.length + bytes.length);
    merged.set(this.buffer, 0);
    merged.set(bytes, this.buffer.length);
    const { frames, consumed } = parseFrames(merged);
    this.buffer = merged.slice(consumed);
    for (const frame of frames) {
      this.dispatch(frame);
    }
  }

  private dispatch(frame: Frame): void {
    try {
      switch (frame.type) {
        case MSG.MapInfo:
          this.onMapInfo?.(decodeMapInfo(frame.payload));
          break;
        case MSG.ChunkData:
          this.onChunkData?.(frame.payload);
          break;
        case MSG.EntityData:
          this.onEntityData?.(decodeEntityData(frame.payload));
          break;
        case MSG.MoveResult:
          this.onMoveResult?.(frame.payload);
          break;
        case MSG.ChunkUpdate: {
          if (frame.payload.length >= 4) {
            const dv = new DataView(frame.payload.buffer, frame.payload.byteOffset, frame.payload.byteLength);
            const cx = dv.getUint16(0, true);
            const cy = dv.getUint16(2, true);
            this.onChunkUpdate?.(cx, cy, frame.payload.subarray(4));
          }
          break;
        }
        case MSG.CityCaptureResult:
          this.onCityCaptureResult?.(decodeCityCaptureResult(frame.payload));
          break;
        case MSG.Pong: {
          const ts = decodePong(frame.payload);
          this.lastRttMs = Math.max(0, Date.now() - ts);
          this.onPong?.(ts);
          break;
        }
        default:
          // 未知类型:忽略(协议向前兼容)。
          break;
      }
    } catch (err) {
      this.handleError(err instanceof Error ? err : new Error(String(err)));
    }
  }

  private sendFrame(bytes: Uint8Array): void {
    const s = this.socket;
    if (!s || s.readyState !== OPEN) {
      return; // 未连接时静默丢弃;重连后由上层重发(ChunkLoader 重试)
    }
    try {
      s.send(bytes);
    } catch (err) {
      this.handleError(err instanceof Error ? err : new Error(String(err)));
    }
  }

  private startPing(): void {
    this.stopPing();
    if (this.opts.pingIntervalMs > 0) {
      this.pingTimer = setInterval(() => this.sendPing(), this.opts.pingIntervalMs);
    }
  }

  private stopPing(): void {
    if (this.pingTimer) {
      clearInterval(this.pingTimer);
      this.pingTimer = null;
    }
  }

  private clearTimers(): void {
    this.stopPing();
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  private handleError(err: Error): void {
    if (this.onError) {
      this.onError(err);
    } else {
      console.error("[WebSocketClient]", err);
    }
  }
}