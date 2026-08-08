﻿// chunk 纹理生成与 sprite 管理(M1 §6.2,M2 §4 扩展为按图层着色)。

import { Container, Graphics, RenderTexture, Sprite } from "pixi.js";
import type { Application } from "pixi.js";
import type { ChunkTileData } from "../document/MapDocument";
import type { LayerKind } from "../document/LayerManager";
import { CHUNK_PX, CHUNK_SIZE, TILE_PX } from "../utils/constants";
import { terrainColor } from "../utils/terrainColors";
import {
  elevationColor,
  featureColor,
  passabilityColor,
  regionColor,
  resourceLayerColor,
} from "../utils/layerColors";
import type { LayerColor } from "../utils/layerColors";

function chunkKey(cx: number, cy: number): string {
  return `${cx},${cy}`;
}

/**
 * 单图层 chunk 渲染器:每个 chunk 一张 512×512 RenderTexture(64 tile × 8px),
 * 按图层颜色映射(§4.3)着色。纹理只在数据变更时增量重建(§11 禁令 3)。
 * entity 层无 chunk 纹理(实体渲染见 M2-T3 EntityRenderer)。
 */
export class ChunkRenderer {
  /** chunk sprite 所在容器,挂在对应图层 Container 下。 */
  readonly layer = new Container();

  private readonly app: Application;
  private readonly kind: LayerKind;
  private readonly textures = new Map<string, RenderTexture>();
  private readonly sprites = new Map<string, Sprite>();
  // 复用一个 Graphics 做纹理绘制源,避免 768 次分配。
  private readonly scratch = new Graphics();

  constructor(app: Application, kind: LayerKind) {
    this.app = app;
    this.kind = kind;
  }

  /** 取 tile 在该图层的目标颜色;null 表示透明(不绘制)。 */
  private tileColor(chunk: ChunkTileData, idx: number): LayerColor | null {
    switch (this.kind) {
      case "terrain":
        return { color: terrainColor(chunk.terrain[idx]), alpha: 1 };
      case "elevation":
        return { color: elevationColor(chunk.elevation[idx]), alpha: 0.7 };
      case "feature":
        return featureColor(chunk.feature[idx]);
      case "resource":
        return resourceLayerColor(chunk.resource[idx], chunk.level[idx]);
      case "region":
        return regionColor(chunk.region[idx]);
      case "passability":
        return passabilityColor(chunk.flags[idx]);
      case "entity":
        return null;
    }
  }

  /** 生成 chunk 的 512×512 RenderTexture(§6.2)。 */
  /** LOD 等级(0=全精度)。 */
  private lodLevel = 0;

  /** 设置 LOD 等级(§7.2)。 */
  setLODLevel(level: number): void {
    this.lodLevel = Math.max(0, Math.min(3, level));
  }

  generateChunkTexture(chunk: ChunkTileData): RenderTexture {
    const texture = RenderTexture.create({ width: CHUNK_PX, height: CHUNK_PX });
    const graphics = this.scratch;
    graphics.clear();
    const step = 1 << this.lodLevel; // 1, 2, 4, 8
    if (step === 1) {
      // 全精度:逐 tile 渲染
      for (let ly = 0; ly < CHUNK_SIZE; ly++) {
        for (let lx = 0; lx < CHUNK_SIZE; lx++) {
          const idx = ly * CHUNK_SIZE + lx;
          const tile = this.tileColor(chunk, idx);
          if (!tile) continue;
          graphics.rect(lx * TILE_PX, ly * TILE_PX, TILE_PX, TILE_PX);
          graphics.fill({ color: tile.color, alpha: tile.alpha });
        }
      }
    } else {
      // LOD 渲染:合并 step x step tile 为 1 个色块(§7.2)
      for (let ly = 0; ly < CHUNK_SIZE; ly += step) {
        for (let lx = 0; lx < CHUNK_SIZE; lx += step) {
          // 取合并区域的多数颜色
          const merged = this.mergeTileColors(chunk, lx, ly, step);
          if (!merged) continue;
          graphics.rect(lx * TILE_PX, ly * TILE_PX, step * TILE_PX, step * TILE_PX);
          graphics.fill({ color: merged.color, alpha: merged.alpha });
        }
      }
    }
    this.app.renderer.render({ container: graphics, target: texture });
    return texture;
  }

  /** 合并 step x step 区域内的 tile 颜色(§7.2:取多数颜色)。 */
  private mergeTileColors(chunk: ChunkTileData, lx0: number, ly0: number, step: number): LayerColor | null {
    const colors: LayerColor[] = [];
    for (let dy = 0; dy < step && ly0 + dy < CHUNK_SIZE; dy++) {
      for (let dx = 0; dx < step && lx0 + dx < CHUNK_SIZE; dx++) {
        const idx = (ly0 + dy) * CHUNK_SIZE + (lx0 + dx);
        const c = this.tileColor(chunk, idx);
        if (c) colors.push(c);
      }
    }
    if (colors.length === 0) return null;
    // 取第一个非透明色作为合并色(简单策略)
    return colors[0];
  }

  /** 为 chunk 生成纹理并加入图层;坐标取整数世界像素(§11 禁令 6)。 */
  addChunk(chunk: ChunkTileData): void {
    const key = chunkKey(chunk.cx, chunk.cy);
    if (this.sprites.has(key)) {
      return;
    }
    const texture = this.generateChunkTexture(chunk);
    const sprite = new Sprite(texture);
    sprite.position.set(chunk.cx * CHUNK_PX, chunk.cy * CHUNK_PX);
    this.layer.addChild(sprite);
    this.textures.set(key, texture);
    this.sprites.set(key, sprite);
  }

  /** 数据变更后增量重绘单个 chunk 的纹理。 */
  updateChunk(chunk: ChunkTileData): void {
    const key = chunkKey(chunk.cx, chunk.cy);
    const sprite = this.sprites.get(key);
    if (!sprite) {
      this.addChunk(chunk);
      return;
    }
    const oldTexture = this.textures.get(key);
    const texture = this.generateChunkTexture(chunk);
    sprite.texture = texture;
    this.textures.set(key, texture);
    oldTexture?.destroy();
  }

  /** 可见性裁剪(§6.4):只保留 visibleKeys 中 chunk 的 sprite 可见。 */
  applyCulling(visibleKeys: Set<string>): void {
    for (const [key, sprite] of this.sprites) {
      sprite.visible = visibleKeys.has(key);
    }
  }

  /** 清空全部 sprite 与纹理。 */
  clear(): void {
    for (const sprite of this.sprites.values()) {
      sprite.destroy();
    }
    for (const texture of this.textures.values()) {
      texture.destroy();
    }
    this.sprites.clear();
    this.textures.clear();
    this.layer.removeChildren();
  }

  destroy(): void {
    this.clear();
    this.scratch.destroy();
    this.layer.destroy();
  }
}