// 视口系统(M1 §7):平移/缩放交互、坐标转换、可见 chunk 裁剪。

import type { ChunkCoord, MapInfo } from "../document/MapDocument";
import { CHUNK_PX, TILE_PX } from "../utils/constants";
import type { PixiApp } from "./PixiApp";

export interface ScreenPoint {
  x: number;
  y: number;
}

export interface WorldPoint {
  x: number;
  y: number;
}

export interface TileCoord {
  x: number;
  y: number;
}

/** §7.3:视口左上角世界坐标(px)、屏幕尺寸、缩放比。 */
export interface ViewportState {
  x: number;
  y: number;
  screenWidth: number;
  screenHeight: number;
  zoom: number;
}

/** 世界坐标下的可见区域矩形(px)。 */
export interface ViewportRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 4;

/** 键盘平移速度(屏幕 px/s)。 */
const KEY_PAN_SPEED = 600;

const KEY_DIRS: Record<string, WorldPoint> = {
  KeyW: { x: 0, y: -1 },
  ArrowUp: { x: 0, y: -1 },
  KeyS: { x: 0, y: 1 },
  ArrowDown: { x: 0, y: 1 },
  KeyA: { x: -1, y: 0 },
  ArrowLeft: { x: -1, y: 0 },
  KeyD: { x: 1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
};

/** 屏幕坐标 → 世界坐标(像素)。 */
export function screenToWorld(
  screen: ScreenPoint,
  viewport: ViewportState,
): WorldPoint {
  return {
    x: screen.x / viewport.zoom + viewport.x,
    y: screen.y / viewport.zoom + viewport.y,
  };
}

/** 世界坐标 → 屏幕坐标(像素)。 */
export function worldToScreen(
  world: WorldPoint,
  viewport: ViewportState,
): ScreenPoint {
  return {
    x: (world.x - viewport.x) * viewport.zoom,
    y: (world.y - viewport.y) * viewport.zoom,
  };
}

/** 世界坐标(px)→ tile 坐标,向下取整。 */
export function worldToTile(world: WorldPoint): TileCoord {
  return {
    x: Math.floor(world.x / TILE_PX),
    y: Math.floor(world.y / TILE_PX),
  };
}

/** tile 坐标 → 世界坐标(tile 左上角,px)。 */
export function tileToWorld(tile: TileCoord): WorldPoint {
  return { x: tile.x * TILE_PX, y: tile.y * TILE_PX };
}

/** 屏幕坐标 → tile 坐标(组合)。 */
export function screenToTile(
  screen: ScreenPoint,
  viewport: ViewportState,
): TileCoord {
  return worldToTile(screenToWorld(screen, viewport));
}

/** 可见 chunk 裁剪(§6.4),viewport 为世界 px 矩形。 */
export function getVisibleChunks(
  viewport: ViewportRect,
  info: MapInfo,
): ChunkCoord[] {
  const cxMin = Math.max(0, Math.floor(viewport.x / CHUNK_PX));
  const cyMin = Math.max(0, Math.floor(viewport.y / CHUNK_PX));
  const cxMax = Math.min(
    info.chunksX - 1,
    Math.floor((viewport.x + viewport.w) / CHUNK_PX),
  );
  const cyMax = Math.min(
    info.chunksY - 1,
    Math.floor((viewport.y + viewport.h) / CHUNK_PX),
  );
  const result: ChunkCoord[] = [];
  for (let cy = cyMin; cy <= cyMax; cy++) {
    for (let cx = cxMin; cx <= cxMax; cx++) {
      result.push({ cx, cy });
    }
  }
  return result;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}

/** 上报给 StatusBar/小地图的状态(M2-T5:扩展世界坐标视口)。 */
export interface ViewportStatus {
  zoom: number;
  visibleChunkCount: number;
  hoverTile: TileCoord | null;
  /** M2-T5:可见区域的世界坐标矩形(px),小地图视口指示器用。 */
  worldX: number;
  worldY: number;
  worldWidth: number;
  worldHeight: number;
}

/** 焦点在输入控件上时跳过画布快捷键(EditorCanvas 复用)。 */
export function isEditableTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement
  );
}

/**
 * 视口控制器:中键/空格+左键拖拽平移、滚轮以鼠标为中心缩放
 * (0.25x–4x)、WASD/方向键平移;每次变更后统一变换 viewportContainer
 * (禁令 4)并手动渲染一帧(禁令 5)。
 */
export class ViewportController {
  private state: ViewportState;
  private readonly worldW: number;
  private readonly worldH: number;
  private dragging = false;
  private spaceDown = false;
  private lastPointer: ScreenPoint = { x: 0, y: 0 };
  private readonly keysDown = new Set<string>();
  private rafId = 0;
  private lastTick = 0;
  private hoverTile: TileCoord | null = null;
  private visibleCount = 0;
  private host: HTMLElement | null = null;
  private resizeObserver: ResizeObserver | null = null;

  constructor(
    private readonly view: PixiApp,
    private readonly info: MapInfo,
    private readonly onStatus?: (status: ViewportStatus) => void,
  ) {
    this.worldW = info.width * TILE_PX;
    this.worldH = info.height * TILE_PX;
    this.state = {
      x: 0,
      y: 0,
      screenWidth: view.app.screen.width,
      screenHeight: view.app.screen.height,
      zoom: 1,
    };
  }

  attach(host: HTMLElement): void {
    this.host = host;
    host.addEventListener("pointerdown", this.onPointerDown);
    host.addEventListener("pointermove", this.onPointerMove);
    host.addEventListener("pointerleave", this.onPointerLeave);
    window.addEventListener("pointerup", this.onPointerUp);
    host.addEventListener("wheel", this.onWheel, { passive: false });
    window.addEventListener("keydown", this.onKeyDown);
    window.addEventListener("keyup", this.onKeyUp);
    this.resizeObserver = new ResizeObserver(() => {
      if (!this.host) {
        return;
      }
      this.state.screenWidth = this.host.clientWidth;
      this.state.screenHeight = this.host.clientHeight;
      this.clampPan();
      this.apply();
    });
    this.resizeObserver.observe(host);
    this.apply();
  }

  detach(): void {
    const host = this.host;
    if (host) {
      host.removeEventListener("pointerdown", this.onPointerDown);
      host.removeEventListener("pointermove", this.onPointerMove);
      host.removeEventListener("pointerleave", this.onPointerLeave);
      host.removeEventListener("wheel", this.onWheel);
    }
    window.removeEventListener("pointerup", this.onPointerUp);
    window.removeEventListener("keydown", this.onKeyDown);
    window.removeEventListener("keyup", this.onKeyUp);
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
    this.host = null;
  }

  getState(): ViewportState {
    return { ...this.state };
  }

  /** SelectionOverlay 用于区分平移拖拽与选区拖拽。 */
  get isPanning(): boolean {
    return this.dragging;
  }

  /** 相对 host 的屏幕坐标。 */
  private toScreenPoint(e: { clientX: number; clientY: number }): ScreenPoint {
    const rect = this.host?.getBoundingClientRect();
    return {
      x: e.clientX - (rect?.left ?? 0),
      y: e.clientY - (rect?.top ?? 0),
    };
  }

  private onPointerDown = (e: PointerEvent): void => {
    const pan = e.button === 1 || (e.button === 0 && this.spaceDown);
    if (!pan) {
      return;
    }
    this.dragging = true;
    this.lastPointer = { x: e.clientX, y: e.clientY };
    e.preventDefault();
  };

  private onPointerMove = (e: PointerEvent): void => {
    if (this.dragging) {
      const dx = e.clientX - this.lastPointer.x;
      const dy = e.clientY - this.lastPointer.y;
      this.lastPointer = { x: e.clientX, y: e.clientY };
      this.state.x -= dx / this.state.zoom;
      this.state.y -= dy / this.state.zoom;
      this.clampPan();
    }
    const tile = screenToTile(this.toScreenPoint(e), this.state);
    const inBounds =
      tile.x >= 0 &&
      tile.y >= 0 &&
      tile.x < this.info.width &&
      tile.y < this.info.height;
    const next = inBounds ? tile : null;
    const changed =
      next?.x !== this.hoverTile?.x || next?.y !== this.hoverTile?.y;
    this.hoverTile = next;
    if (this.dragging) {
      this.apply();
    } else if (changed) {
      this.emitStatus();
    }
  };

  private onPointerLeave = (): void => {
    if (this.hoverTile !== null) {
      this.hoverTile = null;
      this.emitStatus();
    }
  };

  private onPointerUp = (e: PointerEvent): void => {
    if (this.dragging && (e.button === 1 || e.button === 0)) {
      this.dragging = false;
    }
  };

  private onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    const screen = this.toScreenPoint(e);
    const anchor = screenToWorld(screen, this.state);
    const factor = Math.exp(-e.deltaY * 0.001);
    const zoom = clamp(this.state.zoom * factor, MIN_ZOOM, MAX_ZOOM);
    if (zoom === this.state.zoom) {
      return;
    }
    this.state.zoom = zoom;
    // 保持鼠标下的世界点不动。
    this.state.x = anchor.x - screen.x / zoom;
    this.state.y = anchor.y - screen.y / zoom;
    this.clampPan();
    this.apply();
  };

  private onKeyDown = (e: KeyboardEvent): void => {
    if (isEditableTarget(e.target)) {
      return;
    }
    if (e.code === "Space") {
      this.spaceDown = true;
      e.preventDefault();
    }
    if (KEY_DIRS[e.code]) {
      this.keysDown.add(e.code);
      this.startTick();
      e.preventDefault();
    }
  };

  private onKeyUp = (e: KeyboardEvent): void => {
    if (e.code === "Space") {
      this.spaceDown = false;
    }
    if (this.keysDown.delete(e.code) && this.keysDown.size === 0) {
      if (this.rafId) {
        cancelAnimationFrame(this.rafId);
        this.rafId = 0;
      }
    }
  };

  /** 键盘平移的 rAF 循环:仅在按键按下期间运行(禁令 5)。 */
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
    this.state.x += (dx * KEY_PAN_SPEED * dt) / this.state.zoom;
    this.state.y += (dy * KEY_PAN_SPEED * dt) / this.state.zoom;
    this.clampPan();
    this.apply();
    if (this.keysDown.size > 0) {
      this.rafId = requestAnimationFrame(this.tick);
    } else {
      this.rafId = 0;
    }
  };

  /** M2-T5:小地图导航——把指定世界坐标点移到视口中心。 */
  centerOn(worldX: number, worldY: number): void {
    const viewW = this.state.screenWidth / this.state.zoom;
    const viewH = this.state.screenHeight / this.state.zoom;
    this.state.x = worldX - viewW / 2;
    this.state.y = worldY - viewH / 2;
    this.clampPan();
    this.apply();
  }

  private clampPan(): void {
    const viewW = this.state.screenWidth / this.state.zoom;
    const viewH = this.state.screenHeight / this.state.zoom;
    this.state.x = clamp(this.state.x, 0, Math.max(0, this.worldW - viewW));
    this.state.y = clamp(this.state.y, 0, Math.max(0, this.worldH - viewH));
  }

  /** M2-T4:最近一次视口矩形(数据变化后重绘区划边界用)。 */
  private lastRect: ViewportRect | null = null;
  private lastZoom = 1;

  /** M2-T4:区划数据变化后按当前视口重绘边界(禁令 6:不缓存)。 */
  refreshRegionOverlay(): void {
    if (this.lastRect) {
      this.view.regionOverlay.redraw(this.lastRect, this.lastZoom);
      this.view.heatmapRenderer.redraw(this.lastRect, this.lastZoom);
      this.view.moveCostOverlay.redraw(this.lastRect, this.lastZoom);
      this.view.render();
    }
  }

  /** 应用视口状态:容器变换 + chunk 裁剪 + 手动渲染 + 状态上报。 */
  private apply(): void {
    const { x, y, zoom } = this.state;
    this.view.viewportContainer.position.set(
      -Math.round(x * zoom),
      -Math.round(y * zoom),
    );
    this.view.viewportContainer.scale.set(zoom);
    const rect: ViewportRect = {
      x,
      y,
      w: this.state.screenWidth / zoom,
      h: this.state.screenHeight / zoom,
    };
    const visible = getVisibleChunks(rect, this.info);
    const keys = new Set(visible.map((c) => `${c.cx},${c.cy}`));
    this.view.layerRenderer.applyCulling(keys);
    this.visibleCount = visible.length;
    this.lastRect = rect;
    this.lastZoom = zoom;
    // M14-T3:LOD 等级随缩放变化时重绘(§7.1)
    if (this.view.lodManager.update(zoom)) {
      this.view.setLODLevel(this.view.lodManager.currentLevel);
      // LOD 变化需要重建所有 chunk 纹理
      // (通过 setDocument 全量重绘)
    }
    this.view.regionOverlay.redraw(rect, zoom);
    this.view.heatmapRenderer.redraw(rect, zoom);
    this.view.moveCostOverlay.redraw(rect, zoom);
    this.view.gridOverlay.redraw(rect, zoom);
    this.view.selectionOverlay.redraw(zoom);
    this.view.render();
    this.emitStatus();
  }

  private emitStatus(): void {
    const zoom = this.state.zoom;
    this.onStatus?.({
      zoom,
      visibleChunkCount: this.visibleCount,
      hoverTile: this.hoverTile,
      worldX: this.state.x,
      worldY: this.state.y,
      worldWidth: this.state.screenWidth / zoom,
      worldHeight: this.state.screenHeight / zoom,
    });
  }
}
