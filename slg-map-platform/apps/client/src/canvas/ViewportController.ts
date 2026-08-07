// 视口控制(M4-T1;复用 M1 editor ViewportController 方案)。
// 职责:拖拽平移、滚轮缩放(以光标为锚点)、键盘 WASD/方向键平移、
// 屏幕<->世界坐标换算、可见 chunk 计算、viewportContainer 变换应用。

import type { Application, Container } from "pixi.js";
import { CHUNK_PX } from "./ChunkRenderer";

/** 视口矩形(世界像素),zoom 随附以便调用方做 LOD 判定。 */
export interface ViewportRect {
  x: number;
  y: number;
  w: number;
  h: number;
  zoom: number;
}

export interface ViewportStatus {
  zoom: number;
  worldX: number;
  worldY: number;
  visibleChunkCount: number;
}

export const MIN_ZOOM = 0.125;
export const MAX_ZOOM = 4;

const KEY_PAN_SPEED = 900; // 世界像素/秒
const KEY_DIRS: Record<string, { x: number; y: number }> = {
  ArrowUp: { x: 0, y: -1 },
  KeyW: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
  KeyS: { x: 0, y: 1 },
  ArrowLeft: { x: -1, y: 0 },
  KeyA: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  KeyD: { x: 1, y: 0 },
};

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}

export class ViewportController {
  /** 视口变化(平移/缩放/尺寸)后回调,用于流式加载。 */
  onViewportChange?: (rect: ViewportRect) => void;
  /** 状态上报(HUD 用)。 */
  onStatus?: (status: ViewportStatus) => void;

  private x = 0;
  private y = 0;
  private zoom = 1;
  private screenWidth = 0;
  private screenHeight = 0;
  private visibleChunkCount = 0;

  private dragging = false;
  private lastPointer = { x: 0, y: 0 };
  private readonly keysDown = new Set<string>();
  private rafId = 0;
  private lastTick = 0;
  private resizeObserver: ResizeObserver | null = null;
  private canvas: HTMLCanvasElement | null = null;

  constructor(
    private readonly app: Application,
    private readonly viewportContainer: Container,
    private readonly worldW: number,
    private readonly worldH: number,
    private readonly chunksX: number,
    private readonly chunksY: number,
  ) {}

  /** 绑定交互事件;host 用于尺寸观察。 */
  attach(canvas: HTMLCanvasElement, host: HTMLElement): void {
    this.canvas = canvas;
    canvas.addEventListener("pointerdown", this.onPointerDown);
    canvas.addEventListener("pointermove", this.onPointerMove);
    window.addEventListener("pointerup", this.onPointerUp);
    canvas.addEventListener("wheel", this.onWheel, { passive: false });
    window.addEventListener("keydown", this.onKeyDown);
    window.addEventListener("keyup", this.onKeyUp);
    this.resizeObserver = new ResizeObserver(() => this.syncSize());
    this.resizeObserver.observe(host);
    this.syncSize();
  }

  private syncSize(): void {
    if (!this.canvas) {
      return;
    }
    this.screenWidth = this.canvas.clientWidth;
    this.screenHeight = this.canvas.clientHeight;
    this.clampPan();
    this.apply();
  }

  getRect(): ViewportRect {
    return {
      x: this.x,
      y: this.y,
      w: this.screenWidth / this.zoom,
      h: this.screenHeight / this.zoom,
      zoom: this.zoom,
    };
  }

  screenToWorld(sx: number, sy: number): { x: number; y: number } {
    return { x: sx / this.zoom + this.x, y: sy / this.zoom + this.y };
  }

  /** 屏幕点 -> tile 坐标(调用方负责 clamp 到地图范围)。 */
  tileAt(sx: number, sy: number, tilePx: number): { tx: number; ty: number } {
    const w = this.screenToWorld(sx, sy);
    return { tx: Math.floor(w.x / tilePx), ty: Math.floor(w.y / tilePx) };
  }

  /** 初始视角:整图可容纳则适配屏幕,否则取最小缩放并居中。 */
  fitMap(): void {
    const fit = Math.min(this.screenWidth / this.worldW, this.screenHeight / this.worldH);
    this.zoom = clamp(fit, MIN_ZOOM, MAX_ZOOM);
    this.centerOn(this.worldW / 2, this.worldH / 2);
  }

  /** 把指定世界坐标点移到视口中心(M5 小地图点击导航预留)。 */
  centerOn(worldX: number, worldY: number): void {
    this.x = worldX - this.screenWidth / this.zoom / 2;
    this.y = worldY - this.screenHeight / this.zoom / 2;
    this.clampPan();
    this.apply();
  }

  /** 与矩形相交的 chunk 坐标列表(clamp 到地图范围)。 */
  visibleChunksIn(rect: ViewportRect): { cx: number; cy: number }[] {
    const cx0 = clamp(Math.floor(rect.x / CHUNK_PX), 0, this.chunksX - 1);
    const cy0 = clamp(Math.floor(rect.y / CHUNK_PX), 0, this.chunksY - 1);
    const cx1 = clamp(Math.floor((rect.x + rect.w) / CHUNK_PX), 0, this.chunksX - 1);
    const cy1 = clamp(Math.floor((rect.y + rect.h) / CHUNK_PX), 0, this.chunksY - 1);
    const out: { cx: number; cy: number }[] = [];
    for (let cy = cy0; cy <= cy1; cy++) {
      for (let cx = cx0; cx <= cx1; cx++) {
        out.push({ cx, cy });
      }
    }
    return out;
  }

  private onPointerDown = (e: PointerEvent): void => {
    if (e.button !== 0 && e.button !== 1) {
      return; // 右键留给 T3 寻路
    }
    this.dragging = true;
    this.lastPointer = { x: e.clientX, y: e.clientY };
    this.canvas?.setPointerCapture(e.pointerId);
  };

  private onPointerMove = (e: PointerEvent): void => {
    if (!this.dragging) {
      return;
    }
    const dx = e.clientX - this.lastPointer.x;
    const dy = e.clientY - this.lastPointer.y;
    this.lastPointer = { x: e.clientX, y: e.clientY };
    this.x -= dx / this.zoom;
    this.y -= dy / this.zoom;
    this.clampPan();
    this.apply();
  };

  private onPointerUp = (e: PointerEvent): void => {
    if (!this.dragging) {
      return;
    }
    this.dragging = false;
    try {
      this.canvas?.releasePointerCapture(e.pointerId);
    } catch {
      // 捕获已释放则忽略
    }
  };

  private onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    if (!this.canvas) {
      return;
    }
    const rect = this.canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const before = this.screenToWorld(sx, sy);
    const factor = Math.exp(-e.deltaY * 0.0012);
    this.zoom = clamp(this.zoom * factor, MIN_ZOOM, MAX_ZOOM);
    this.x = before.x - sx / this.zoom;
    this.y = before.y - sy / this.zoom;
    this.clampPan();
    this.apply();
  };

  private onKeyDown = (e: KeyboardEvent): void => {
    const target = e.target;
    if (target instanceof HTMLElement && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) {
      return;
    }
    if (KEY_DIRS[e.code]) {
      this.keysDown.add(e.code);
      this.startTick();
      e.preventDefault();
    }
  };

  private onKeyUp = (e: KeyboardEvent): void => {
    if (this.keysDown.delete(e.code) && this.keysDown.size === 0 && this.rafId !== 0) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
  };

  /** 键盘平移 rAF 循环:仅在按键按住期间运行。 */
  private startTick(): void {
    if (this.rafId === 0) {
      this.lastTick = performance.now();
      this.rafId = requestAnimationFrame(this.tick);
    }
  }

  private tick = (now: number): void => {
    const dt = Math.min((now - this.lastTick) / 1000, 0.1);
    this.lastTick = now;
    let dx = 0;
    let dy = 0;
    for (const code of this.keysDown) {
      dx += KEY_DIRS[code].x;
      dy += KEY_DIRS[code].y;
    }
    this.x += (dx * KEY_PAN_SPEED * dt) / this.zoom;
    this.y += (dy * KEY_PAN_SPEED * dt) / this.zoom;
    this.clampPan();
    this.apply();
    if (this.keysDown.size > 0) {
      this.rafId = requestAnimationFrame(this.tick);
    } else {
      this.rafId = 0;
    }
  };

  private clampPan(): void {
    const viewW = this.screenWidth / this.zoom;
    const viewH = this.screenHeight / this.zoom;
    // 视野大于地图时居中(整图浏览),否则限制在地图范围内。
    this.x = viewW >= this.worldW ? (this.worldW - viewW) / 2 : clamp(this.x, 0, this.worldW - viewW);
    this.y = viewH >= this.worldH ? (this.worldH - viewH) / 2 : clamp(this.y, 0, this.worldH - viewH);
  }

  /** 应用视口变换并发出回调(自动 ticker 负责渲染,无需手动 render)。 */
  private apply(): void {
    // 引用 app 以确保生命周期关联(渲染由 ticker 驱动)。
    void this.app;
    this.viewportContainer.position.set(-Math.round(this.x * this.zoom), -Math.round(this.y * this.zoom));
    this.viewportContainer.scale.set(this.zoom);
    const rect = this.getRect();
    this.visibleChunkCount = this.visibleChunksIn(rect).length;
    this.onViewportChange?.(rect);
    this.onStatus?.({
      zoom: this.zoom,
      worldX: this.x,
      worldY: this.y,
      visibleChunkCount: this.visibleChunkCount,
    });
  }

  destroy(): void {
    if (this.rafId !== 0) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
    this.resizeObserver?.disconnect();
    this.canvas?.removeEventListener("pointerdown", this.onPointerDown);
    this.canvas?.removeEventListener("pointermove", this.onPointerMove);
    window.removeEventListener("pointerup", this.onPointerUp);
    this.canvas?.removeEventListener("wheel", this.onWheel);
    window.removeEventListener("keydown", this.onKeyDown);
    window.removeEventListener("keyup", this.onKeyUp);
    this.canvas = null;
  }
}