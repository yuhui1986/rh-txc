// chunk 地形纹理渲染(M4-T1;复用 M1 editor ChunkRenderer 方案:
// 每 chunk 一张 RenderTexture + Sprite,增量增删,可见性裁剪,双档 LOD 纹理)。
//
// M4 性能修复(人工验证 A3/A8 反馈):
// 1) buildTexture 按颜色合批填充(4096 次独立 fill → ≤9 次 fill),
//    Graphics 指令量大降,单 chunk 纹理构建提速约一个数量级;
// 2) 纹理构建改为帧预算队列(addChunk/setTier 入队,rAF 分帧消化,
//    每帧 ≤ BUILD_BUDGET_MS),流式加载与 LOD 换档不再同步卡顿;
// 3) 新生成 sprite 按最近一次可见性裁剪结果设 visible,避免越界闪现/永不可见。

import { Container, Graphics, RenderTexture, Sprite } from "pixi.js";
import type { Application } from "pixi.js";
import type { ChunkTileData } from "../wasm/map_core";

/** chunk 边长(tile 数),与 map-core CHUNK_SIZE 一致。 */
export const CHUNK_SIZE = 64;
/** 每 tile 世界像素(高档纹理 8px/tile)。 */
export const TILE_PX = 8;
/** chunk 世界像素边长 = 64 × 8 = 512(sprite 定位基准,与纹理档位无关)。 */
export const CHUNK_PX = CHUNK_SIZE * TILE_PX;
/** 缩放低于该阈值切低档纹理(LOD,防缩小时显存爆炸)。 */
export const LOD_ZOOM_THRESHOLD = 0.45;

/** 纹理档位:0=高档 512²(8px/tile),1=低档 128²(2px/tile)。 */
export type TextureTier = 0 | 1;
const TILE_PX_LO = 2;

/** 每帧纹理构建时间预算(ms);超出部分顺延到下一帧。 */
const BUILD_BUDGET_MS = 4;

// 地形色板(与 map-core 导出 minimap 色板、editor terrainColors.ts 一致)。
// 导出供小地图复用(T5),保证两处配色一致。
export const TERRAIN_COLORS: Record<number, number> = {
  0: 0x90ee90, // 平原
  1: 0x228b22, // 森林
  2: 0x808080, // 山
  3: 0x4169e1, // 河
  4: 0x1e90ff, // 湖
  5: 0x000080, // 海
  6: 0xd2b48c, // 路
  7: 0xf4e04d, // 沙地
  255: 0x333333, // 未分配
};
/** 枚举外的值用品红醒目色(提示数据异常)。 */
export const FALLBACK_COLOR = 0xff00ff;

export function chunkKey(cx: number, cy: number): string {
  return `${cx},${cy}`;
}

/** rAF 调度(浏览器);node 环境退化为 setTimeout(测试/SSR 可用)。 */
function scheduleFrame(cb: () => void): void {
  if (typeof requestAnimationFrame === "function") {
    requestAnimationFrame(cb);
  } else {
    setTimeout(cb, 16);
  }
}

function nowMs(): number {
  return typeof performance !== "undefined" ? performance.now() : Date.now();
}

/**
 * chunk 渲染器:chunk 数据 -> 纹理 sprite。
 * 纹理只在 addChunk/setTier 时生成;卸载只释放纹理,数据由 ChunkLoader 保留(§10.4)。
 * 纹理构建经帧预算队列异步消化(见文件头 M4 性能修复)。
 */
export class ChunkRenderer {
  /** chunk sprite 容器,挂在 chunkLayer 下。 */
  readonly layer = new Container();

  private tier: TextureTier = 0;
  private readonly textures = new Map<string, RenderTexture>();
  private readonly sprites = new Map<string, Sprite>();
  /** 驻留 chunk 的数据引用,供 LOD 换档重建纹理。 */
  private readonly dataByKey = new Map<string, ChunkTileData>();
  /** 复用 Graphics 作纹理绘制源,避免重复分配。 */
  private readonly scratch = new Graphics();
  /** 待构建/重建纹理的 chunk key 队列(FIFO;弹出时已卸载者跳过)。 */
  private readonly buildQueue: string[] = [];
  private pumpScheduled = false;
  /** 最近一次 applyCulling 的可见集合(新建 sprite 依此定 visible)。 */
  private lastVisibleKeys: Set<string> | null = null;
  private destroyed = false;

  constructor(private readonly app: Application) {}

  get residentCount(): number {
    return this.sprites.size;
  }

  currentTier(): TextureTier {
    return this.tier;
  }

  hasChunk(cx: number, cy: number): boolean {
    return this.dataByKey.has(chunkKey(cx, cy));
  }

  /** 切换 LOD 档位;驻留 chunk 纹理重建全部入队分帧消化(不再同步批量重建)。 */
  setTier(tier: TextureTier): void {
    if (tier === this.tier) {
      return;
    }
    this.tier = tier;
    for (const key of this.dataByKey.keys()) {
      this.buildQueue.push(key);
    }
    this.schedulePump();
  }

  /** 登记 chunk 并排队生成纹理(幂等);实际构建在后续帧预算内完成。 */
  addChunk(data: ChunkTileData): void {
    const key = chunkKey(data.cx, data.cy);
    if (this.dataByKey.has(key)) {
      return;
    }
    this.dataByKey.set(key, data);
    this.buildQueue.push(key);
    this.schedulePump();
  }

  /** 流式卸载:释放 sprite 与纹理(§6.2;tile 数据保留在 ChunkLoader)。 */
  removeChunk(cx: number, cy: number): void {
    const key = chunkKey(cx, cy);
    this.dataByKey.delete(key); // 队列中残留的该 key 弹出时跳过
    const sprite = this.sprites.get(key);
    if (!sprite) {
      return;
    }
    sprite.destroy();
    this.textures.get(key)?.destroy();
    this.sprites.delete(key);
    this.textures.delete(key);
  }

  /** 可见性裁剪:只绘制 visibleKeys 中的 chunk(未构建完成的天然跳过)。 */
  applyCulling(visibleKeys: Set<string>): void {
    this.lastVisibleKeys = visibleKeys;
    for (const [key, sprite] of this.sprites) {
      sprite.visible = visibleKeys.has(key);
    }
  }

  clear(): void {
    this.buildQueue.length = 0;
    this.lastVisibleKeys = null;
    for (const sprite of this.sprites.values()) {
      sprite.destroy();
    }
    for (const texture of this.textures.values()) {
      texture.destroy();
    }
    this.sprites.clear();
    this.textures.clear();
    this.dataByKey.clear();
    this.layer.removeChildren();
  }

  destroy(): void {
    this.destroyed = true;
    this.clear();
    this.scratch.destroy();
    this.layer.destroy();
  }

  private schedulePump(): void {
    if (this.pumpScheduled || this.destroyed) {
      return;
    }
    this.pumpScheduled = true;
    scheduleFrame(() => {
      this.pumpScheduled = false;
      this.pump();
    });
  }

  /** 帧预算内消化构建队列;队列未尽则继续调度下一帧。 */
  private pump(): void {
    if (this.destroyed) {
      return;
    }
    const deadline = nowMs() + BUILD_BUDGET_MS;
    while (this.buildQueue.length > 0) {
      const key = this.buildQueue.shift() as string;
      if (this.dataByKey.has(key)) {
        this.buildNow(key);
      }
      if (nowMs() >= deadline) {
        break; // 至少构建 1 个后再判断预算,保证进度
      }
    }
    if (this.buildQueue.length > 0) {
      this.schedulePump();
    }
  }

  /** 立即构建/重建单个 chunk 的纹理与 sprite。 */
  private buildNow(key: string): void {
    const data = this.dataByKey.get(key);
    if (!data) {
      return;
    }
    const texture = this.buildTexture(data);
    let sprite = this.sprites.get(key);
    if (!sprite) {
      sprite = new Sprite(texture);
      sprite.position.set(data.cx * CHUNK_PX, data.cy * CHUNK_PX);
      sprite.width = CHUNK_PX;
      sprite.height = CHUNK_PX;
      // 新 sprite 按最近一次裁剪结果定显隐(无裁剪记录时默认可见)。
      sprite.visible = !this.lastVisibleKeys || this.lastVisibleKeys.has(key);
      this.layer.addChild(sprite);
      this.sprites.set(key, sprite);
    } else {
      sprite.texture = texture;
      sprite.width = CHUNK_PX; // 换档后纹理尺寸变化,重设世界尺寸
      sprite.height = CHUNK_PX;
    }
    this.textures.get(key)?.destroy();
    this.textures.set(key, texture);
  }

  /** 按当前档位生成 chunk 纹理(同色 rect 合批后一次 fill,指令量 ≤9 fill)。 */
  private buildTexture(data: ChunkTileData): RenderTexture {
    const tilePx = this.tier === 0 ? TILE_PX : TILE_PX_LO;
    const size = CHUNK_SIZE * tilePx;
    const texture = RenderTexture.create({ width: size, height: size });
    const g = this.scratch;
    g.clear();
    // 单遍按颜色分桶 tile 下标,再逐色合批 rect + fill。
    const byColor = new Map<number, number[]>();
    const terrain = data.terrain;
    for (let i = 0; i < terrain.length; i++) {
      const color = TERRAIN_COLORS[terrain[i]] ?? FALLBACK_COLOR;
      let list = byColor.get(color);
      if (!list) {
        list = [];
        byColor.set(color, list);
      }
      list.push(i);
    }
    for (const [color, indices] of byColor) {
      for (const i of indices) {
        const lx = i % CHUNK_SIZE;
        const ly = (i / CHUNK_SIZE) | 0;
        g.rect(lx * tilePx, ly * tilePx, tilePx, tilePx);
      }
      g.fill(color);
    }
    this.app.renderer.render({ container: g, target: texture });
    return texture;
  }
}
