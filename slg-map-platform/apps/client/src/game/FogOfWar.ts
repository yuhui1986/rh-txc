// 迷雾状态机(M4-T4,§6.3):Hidden/Explored/Visible 三态,按 tile 存储。
// 渲染由 FogRenderer(src/canvas/FogRenderer.ts)负责;本类为纯逻辑,可在 node 环境单测。

/** 迷雾三态(§6.3)。 */
export enum FogState {
  Hidden = 0, // 未探索,完全黑色
  Explored = 1, // 已探索,半透明黑色
  Visible = 2, // 当前可见,无遮罩
}

/** 一次可见性变更影响的 tile 区域(闭区间),供渲染器增量重绘。 */
export interface FogDirtyRect {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export class FogOfWar {
  readonly width: number;
  readonly height: number;
  /** 每个 tile 的迷雾状态(0=Hidden,Uint8Array 零初始化即全图未探索)。 */
  private fogMap: Uint8Array;
  /** 当前 Visible 的 tile 索引列表:下次更新批量降级 Explored,避免全图扫描。 */
  private visibleList: number[] = [];
  /** 当前可见圆的 tile bbox(并集脏区用)。 */
  private visibleBounds: FogDirtyRect | null = null;
  /**
   * 含已探索(非 Hidden)tile 的 chunk 坐标集合("cx,cy";M4 性能修复:
   * 渲染层据此裁剪——完全未探索区域被不透明迷雾全覆盖,无需绘制地形)。
   * Hidden→Explored/Visible 转移时登记;reset() 清空。
   */
  readonly exploredChunks = new Set<string>();
  private readonly chunkSize: number;
  /** 上一次 updateVisibility 参数签名:未移动时直接跳过(§10.5)。 */
  private lastKey = "";

  constructor(mapWidth: number, mapHeight: number, chunkSize = 64) {
    this.width = mapWidth;
    this.height = mapHeight;
    this.chunkSize = Math.max(1, chunkSize);
    this.fogMap = new Uint8Array(mapWidth * mapHeight);
  }

  /** 获取 tile 迷雾状态;越界按 Hidden 处理(防御性,不抛错)。 */
  getState(x: number, y: number): FogState {
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) {
      return FogState.Hidden;
    }
    return this.fogMap[y * this.width + x] as FogState;
  }

  /**
   * 以玩家位置(浮点 tile 坐标)为圆心、radius 为半径更新视野(§6.3)。
   * 判定使用 tile 中心(x+0.5,y+0.5)到玩家的欧氏距离 ≤ radius。
   * 旧 Visible 圆整体降级为 Explored;返回受影响脏区(未变化返回 null)。
   */
  updateVisibility(playerX: number, playerY: number, radius: number): FogDirtyRect | null {
    if (!(radius > 0) || this.width === 0 || this.height === 0) {
      return null;
    }
    const key = `${playerX}|${playerY}|${radius}`;
    if (key === this.lastKey) {
      return null; // 玩家未移动:迷雾无变化
    }
    this.lastKey = key;

    const fog = this.fogMap;
    const oldBounds = this.visibleBounds;

    // 1) 旧可见圆降级为已探索。
    for (const idx of this.visibleList) {
      fog[idx] = FogState.Explored;
    }
    this.visibleList.length = 0;

    // 2) 新可见圆(tile 中心距离 ≤ r),bbox 先 clamp 到地图范围。
    const minX = Math.max(0, Math.ceil(playerX - radius - 0.5));
    const maxX = Math.min(this.width - 1, Math.floor(playerX + radius - 0.5));
    const minY = Math.max(0, Math.ceil(playerY - radius - 0.5));
    const maxY = Math.min(this.height - 1, Math.floor(playerY + radius - 0.5));
    let newBounds: FogDirtyRect | null = null;
    if (minX <= maxX && minY <= maxY) {
      const r2 = radius * radius;
      for (let y = minY; y <= maxY; y++) {
        const dy = y + 0.5 - playerY;
        const rowBase = y * this.width;
        for (let x = minX; x <= maxX; x++) {
          const dx = x + 0.5 - playerX;
          if (dx * dx + dy * dy <= r2) {
            const idx = rowBase + x;
            if (fog[idx] === FogState.Hidden) {
              this.exploredChunks.add(`${Math.floor(x / this.chunkSize)},${Math.floor(y / this.chunkSize)}`);
            }
            fog[idx] = FogState.Visible;
            this.visibleList.push(idx);
          }
        }
      }
      newBounds = { minX, minY, maxX, maxY };
    }
    this.visibleBounds = newBounds;

    // 3) 脏区 = 旧可见圆 bbox ∪ 新可见圆 bbox。
    if (!oldBounds && !newBounds) {
      return null;
    }
    if (!oldBounds) return newBounds!;
    if (!newBounds) return oldBounds;
    return {
      minX: Math.min(oldBounds.minX, newBounds.minX),
      minY: Math.min(oldBounds.minY, newBounds.minY),
      maxX: Math.max(oldBounds.maxX, newBounds.maxX),
      maxY: Math.max(oldBounds.maxY, newBounds.maxY),
    };
  }

  /**
   * 断线重连重置(§6.3 一期已知限制):迷雾不持久化,全量回到 Hidden。
   * 返回全图脏区(渲染器据此整体重绘)。
   */
  reset(): FogDirtyRect | null {
    if (this.width === 0 || this.height === 0) {
      return null;
    }
    this.fogMap.fill(FogState.Hidden);
    this.visibleList.length = 0;
    this.visibleBounds = null;
    this.lastKey = "";
    this.exploredChunks.clear();
    return { minX: 0, minY: 0, maxX: this.width - 1, maxY: this.height - 1 };
  }
}