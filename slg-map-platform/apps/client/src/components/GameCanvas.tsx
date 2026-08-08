// PixiJS 画布(M4-T1~T5):WASM 初始化、WebSocket 连接(§5.3)、图层栈(§6.1)、
// 视口流式渲染(§6.2)、EntityData 实体层更新(§6.4)、右键寻路行军(§7)、迷雾(§6.3)、
// 小地图(§9-T5,复用 M2 方案)。

import { useCallback, useEffect, useRef, useState } from "react";
import { Application, Container, Graphics } from "pixi.js";
import type { Ticker } from "pixi.js";
import { CHUNK_SIZE, ChunkRenderer, TILE_PX } from "../canvas/ChunkRenderer";
import { ViewportController } from "../canvas/ViewportController";
import { ChunkLoader, WebSocketChunkSource } from "../game/ChunkLoader";
import { PathFinder } from "../game/PathFinder";
import { WebSocketClient } from "../network/WebSocketClient";
import type { ConnectionState } from "../network/WebSocketClient";
import { initWasm } from "../wasm/map_core";
import type { Entity, EntityKind } from "../wasm/map_core";
import { PathOverlay } from "./PathOverlay";
import { FactionOverlay } from "../canvas/FactionOverlay";
import { CityOverlay } from "../canvas/CityOverlay";
import { FOG_CELL, FogRenderer } from "../canvas/FogRenderer";
import { FogOfWar } from "../game/FogOfWar";
import { Minimap } from "./Minimap";

/** 行军速度(§7.2 原型值):12 tile/秒。 */
const MARCH_TILES_PER_SEC = 12;

/** 迷雾视野半径(§6.3 原型值,单位 tile)。 */
const VISION_RADIUS_TILES = 30;

/** 实体类型占位色(§6.4:一期色块,不做正式美术素材)。 */
const ENTITY_KIND_COLORS: Record<EntityKind, number> = {
  main_city: 0xffd700, // 主城 — 金
  sub_city: 0xffa500, // 副城 — 橙
  npc_city: 0xcd7f32, // NPC 城 — 棕
  pass: 0x8b4513, // 关隘 — 深棕
  ferry: 0x00ced1, // 渡口 — 青
  bandit: 0xdc143c, // 匪帮 — 绯红
  resource: 0x32cd32, // 资源点 — 绿
  spawn: 0xba55d3, // 出生点 — 紫
  // M7 新增城池等级
  county: 0x888888, // 县城 — 灰
  prefecture: 0x4488cc, // 郡城 — 蓝
  state_capital: 0xcc8844, // 州府 — 橙棕
  luoyang: 0xffd700, // 洛阳 — 金
};

/** 把实体按 footprint 铺成占位色块(§6.4)。 */
function drawEntities(layer: Container, entities: Entity[]): void {
  const g = new Graphics();
  for (const ent of entities) {
    const color = ENTITY_KIND_COLORS[ent.kind] ?? 0xffffff;
    const tiles: [number, number][] = ent.footprint.length > 0 ? ent.footprint : [[0, 0]];
    for (const [dx, dy] of tiles) {
      g.rect((ent.x + dx) * TILE_PX + 1, (ent.y + dy) * TILE_PX + 1, TILE_PX - 2, TILE_PX - 2);
      g.fill(color);
      g.stroke({ width: 1, color: 0x000000, alpha: 0.6 });
    }
  }
  layer.addChild(g);
}

/** 默认模拟服务端地址:vite dev server 同源 /ws(mockWsServer 插件)。 */
function defaultWsUrl(): string {
  if (typeof window === "undefined") {
    return "ws://localhost:5173/ws";
  }
  const proto = window.location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${window.location.host}/ws`;
}

const STATE_TEXT: Record<ConnectionState, string> = {
  idle: "未连接",
  connecting: "正在连接…",
  connected: "已连接",
  reconnecting: "重连中…",
  closed: "已断开",
};

const STATE_COLOR: Record<ConnectionState, string> = {
  idle: "#8b949e",
  connecting: "#d29922",
  connected: "#3fb950",
  reconnecting: "#d29922",
  closed: "#f85149",
};

interface HudState {
  zoom: number;
  visible: number;
  textured: number;
  loaded: number;
  total: number;
  entities: number;
  fps: number;
}

const overlayStyle: React.CSSProperties = {
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  gap: 8,
  alignItems: "center",
  justifyContent: "center",
  background: "rgba(13, 17, 23, 0.75)",
  fontSize: 14,
  pointerEvents: "none",
  zIndex: 2,
};

const bannerStyle: React.CSSProperties = {
  position: "absolute",
  top: 44,
  left: "50%",
  transform: "translateX(-50%)",
  padding: "4px 12px",
  background: "rgba(13, 17, 23, 0.85)",
  border: "1px solid #d29922",
  borderRadius: 4,
  color: "#d29922",
  fontSize: 12,
  pointerEvents: "none",
  zIndex: 3,
};

const toolbarStyle: React.CSSProperties = {
  position: "absolute",
  top: 8,
  left: 8,
  display: "flex",
  gap: 6,
  alignItems: "center",
  padding: "4px 8px",
  background: "rgba(13, 17, 23, 0.85)",
  border: "1px solid #30363d",
  borderRadius: 4,
  fontSize: 12,
  zIndex: 3,
};

const hudStyle: React.CSSProperties = {
  position: "absolute",
  left: 8,
  bottom: 8,
  padding: "4px 8px",
  background: "rgba(13, 17, 23, 0.75)",
  border: "1px solid #30363d",
  borderRadius: 4,
  fontSize: 12,
  fontVariantNumeric: "tabular-nums",
  pointerEvents: "none",
  zIndex: 1,
};

const toastStyle: React.CSSProperties = {
  position: "absolute",
  bottom: 44,
  left: "50%",
  transform: "translateX(-50%)",
  padding: "6px 14px",
  background: "rgba(13, 17, 23, 0.9)",
  border: "1px solid #8b949e",
  borderRadius: 4,
  color: "#c9d1d9",
  fontSize: 12,
  pointerEvents: "none",
  whiteSpace: "nowrap",
  zIndex: 4,
};

export default function GameCanvas() {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const minimapCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [draftUrl, setDraftUrl] = useState<string>(() => defaultWsUrl());
  const [target, setTarget] = useState<{ url: string; tick: number }>(() => ({
    url: defaultWsUrl(),
    tick: 0,
  }));
  const [status, setStatus] = useState<ConnectionState>("idle");
  const [mapReady, setMapReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [hud, setHud] = useState<HudState | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [playerTile, setPlayerTile] = useState<{ x: number; y: number } | null>(null);
  const [fogEnabled, setFogEnabled] = useState(true);
  const fogEnabledRef = useRef(true);
  const loaderRef = useRef<ChunkLoader | null>(null);
  const controllerRef = useRef<ViewportController | null>(null);
  const fogRendererRef = useRef<FogRenderer | null>(null);

  /** 调试用迷雾开关:关闭=揭开全图(验证地图加载渲染用,M4 人工验证反馈)。 */
  const toggleFog = useCallback((enabled: boolean) => {
    setFogEnabled(enabled);
    fogEnabledRef.current = enabled;
    const fr = fogRendererRef.current;
    if (fr) {
      fr.layer.visible = enabled;
    }
    const ld = loaderRef.current;
    const ct = controllerRef.current;
    if (ld && ct) {
      ld.update(ct.getRect()); // 关闭迷雾时解除裁剪过滤,全图纹理渐进物化
    }
  }, []);

  const reconnect = useCallback((url: string) => {
    setTarget((t) => ({ url, tick: t.tick + 1 }));
    setMapReady(false);
    setError(null);
  }, []);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) {
      return;
    }
    let disposed = false;
    const app = new Application();
    let controller: ViewportController | null = null;
    let loader: ChunkLoader | null = null;
    let chunkSource: WebSocketChunkSource | null = null;
    let chunkRenderer: ChunkRenderer | null = null;
    let entityLayer: Container | null = null;
    let playerLayer: Container | null = null;
    let pathOverlay: PathOverlay | null = null;
      let factionOverlay: FactionOverlay | null = null;
      let cityOverlay: CityOverlay | null = null;
    let playerMarker: Graphics | null = null;
    let finder: PathFinder | null = null;
    let fog: FogOfWar | null = null;
    let fogRenderer: FogRenderer | null = null;
    let minimap: Minimap | null = null;
    /** 上次展开迷雾时玩家所在迷雾格(§10.5:跨格才更新,不逐帧;M4 性能修复)。 */
    let lastFogTile = { x: -1, y: -1 };
    let mapTiles = { w: 0, h: 0 };
    let hudTimer = 0;
    let toastTimer = 0;
    let unsubState: (() => void) | null = null;
    let marchTickerCb: ((ticker: Ticker) => void) | null = null;
    let marchSeq = 0;
    /** 玩家 tile 坐标(行军插值为浮点,静止时位于 tile 中心 = 整数 + 0.5)。 */
    const playerPos = { x: 0, y: 0, placed: false };
    const viewStatus = { zoom: 1, visible: 0 };
    const entityMap = new Map<number, Entity>();

    const client = new WebSocketClient(target.url);

    const showToast = (msg: string): void => {
      if (disposed) {
        return;
      }
      setToast(msg);
      window.clearTimeout(toastTimer);
      toastTimer = window.setTimeout(() => setToast(null), 3000);
    };

    const redrawEntities = (): void => {
      if (!entityLayer) {
        return;
      }
      for (const child of entityLayer.removeChildren()) {
        child.destroy();
      }
      drawEntities(entityLayer, [...entityMap.values()]);
    };

    const updatePlayerMarker = (): void => {
      playerMarker?.position.set(playerPos.x * TILE_PX, playerPos.y * TILE_PX);
    };

    /** 首次落位玩家:取首个 kind='spawn' 实体(§7.1 原型简化)。 */
    const spawnPlayerAt = (tx: number, ty: number): void => {
      playerPos.x = tx + 0.5;
      playerPos.y = ty + 0.5;
      playerPos.placed = true;
      if (!playerMarker && playerLayer) {
        const g = new Graphics();
        g.circle(0, 0, 4);
        g.fill({ color: 0x00e5ff });
        g.circle(0, 0, 6);
        g.stroke({ width: 1.5, color: 0xffffff, alpha: 0.9 });
        playerLayer.addChild(g);
        playerMarker = g;
      }
      updatePlayerMarker();
      // T4(§9-T4):以出生点为中心首次展开视野。
      if (fog && fogRenderer) {
        const dirty = fog.updateVisibility(playerPos.x, playerPos.y, VISION_RADIUS_TILES);
        if (dirty) {
          fogRenderer.applyDirty(dirty);
        }
      }
      // 迷雾裁剪:物化新揭开区域的 chunk 并刷新可见性(M4 性能修复)。
      if (loader && controller) {
        loader.update(controller.getRect());
      }
      setPlayerTile({ x: tx, y: ty });
    };

    const cancelMarch = (): void => {
      if (marchTickerCb) {
        app.ticker.remove(marchTickerCb);
        marchTickerCb = null;
      }
    };

    /** 沿路径匀速行军(ticker 驱动,§7.2 客户端乐观移动)。 */
    const startMarch = (path: Array<[number, number]>): void => {
      cancelMarch();
      if (path.length < 2) {
        return; // 起终点相同,无需移动
      }
      let index = 1;
      let px = playerPos.x;
      let py = playerPos.y;
      const cb = (ticker: Ticker): void => {
        const dt = Math.min(ticker.deltaMS / 1000, 0.1);
        let remaining = MARCH_TILES_PER_SEC * dt;
        while (remaining > 0 && index < path.length) {
          const nx = path[index][0] + 0.5;
          const ny = path[index][1] + 0.5;
          const dx = nx - px;
          const dy = ny - py;
          const dist = Math.hypot(dx, dy);
          if (dist <= remaining) {
            px = nx;
            py = ny;
            remaining -= dist;
            index++;
          } else {
            px += (dx / dist) * remaining;
            py += (dy / dist) * remaining;
            remaining = 0;
          }
        }
        playerPos.x = px;
        playerPos.y = py;
        updatePlayerMarker();
        if (fog && fogRenderer) {
          // 按迷雾格(2×2 tile)粒度节流,减半更新与纹理上传频率(M4 性能修复)。
          const fcx = Math.floor(px / FOG_CELL);
          const fcy = Math.floor(py / FOG_CELL);
          if (fcx !== lastFogTile.x || fcy !== lastFogTile.y) {
            lastFogTile = { x: fcx, y: fcy };
            const dirty = fog.updateVisibility(px, py, VISION_RADIUS_TILES);
            if (dirty) {
              fogRenderer.applyDirty(dirty);
              // 迷雾裁剪:物化新揭开区域的 chunk 并刷新可见性(M4 性能修复)。
              if (loader && controller) {
                loader.update(controller.getRect());
              }
            }
          }
        }
        if (index >= path.length) {
          cancelMarch();
          const last = path[path.length - 1];
          setPlayerTile({ x: last[0], y: last[1] });
        }
      };
      app.ticker.add(cb);
      marchTickerCb = cb;
    };

    /** 右键行军(§7.1):屏幕点 → tile → WASM 寻路 → 覆盖层 + MoveCommand + 行军。 */
    const onRightClick = (e: PointerEvent): void => {
      if (e.button !== 2 || !controller || !finder) {
        return;
      }
      const rect = app.canvas.getBoundingClientRect();
      const { tx, ty } = controller.tileAt(e.clientX - rect.left, e.clientY - rect.top, TILE_PX);
      if (tx < 0 || ty < 0 || tx >= mapTiles.w || ty >= mapTiles.h) {
        return; // 地图外点击:忽略
      }
      if (!playerPos.placed) {
        showToast("玩家尚未出生,请稍候");
        return;
      }
      const seq = ++marchSeq;
      const sx = Math.round(playerPos.x - 0.5);
      const sy = Math.round(playerPos.y - 0.5);
      const activeFinder = finder;
      void (async () => {
        const result = await activeFinder.findPath(sx, sy, tx, ty);
        if (disposed || seq !== marchSeq) {
          return; // 已被更新的命令取代
        }
        if (!result.found) {
          pathOverlay?.clear();
          showToast(result.error ?? "寻路失败");
          return;
        }
        pathOverlay?.show(result.path);
        client.sendMoveCommand(tx, ty);
        startMarch(result.path);
      })();
    };

    (async () => {
      await initWasm();
      if (disposed) {
        return;
      }
      await app.init({
        resizeTo: host,
        background: "#0b0e13",
        antialias: false,
        resolution: 1,
        preference: "webgl",
      });
      if (disposed) {
        app.destroy(true);
        return;
      }
      host.appendChild(app.canvas);
      app.canvas.style.display = "block";
      // 右键行军(T3):屏蔽上下文菜单并监听 pointerdown(button=2)。
      app.canvas.addEventListener("contextmenu", (e) => e.preventDefault());
      app.canvas.addEventListener("pointerdown", onRightClick);

      // 图层栈(§6.1):chunk / entity / path / fog / player(fog 遮罩 path,player 常显)。
      const viewportContainer = new Container();
      const chunkLayer = new Container();
      entityLayer = new Container();
      const pathLayer = new Container();
      playerLayer = new Container();
      const fogLayer = new Container();
      viewportContainer.addChild(chunkLayer, entityLayer, pathLayer, fogLayer, playerLayer);
      app.stage.addChild(viewportContainer);

      chunkRenderer = new ChunkRenderer(app);
      chunkLayer.addChild(chunkRenderer.layer);
      pathOverlay = new PathOverlay(pathLayer);
      factionOverlay = new FactionOverlay();
        cityOverlay = new CityOverlay();
      fogLayer.addChild(factionOverlay.container);
      fogLayer.addChild(cityOverlay.container);

      // WebSocket 流程(§5.3):Connect -> MapInfo -> 按视口 RequestChunk 拉取。
      client.onMapInfo = (info) => {
        if (disposed) {
          return;
        }
        mapTiles = { w: info.width, h: info.height };
        if (!controller) {
          controller = new ViewportController(
            app,
            viewportContainer,
            info.width * TILE_PX,
            info.height * TILE_PX,
            info.chunksX,
            info.chunksY,
          );
          controllerRef.current = controller;
          chunkSource = new WebSocketChunkSource(client);
          loader = new ChunkLoader(chunkSource, chunkRenderer as ChunkRenderer, {
            chunksX: info.chunksX,
            chunksY: info.chunksY,
            totalChunks: info.chunksX * info.chunksY,
            // 迷雾裁剪(M4 性能修复):完全被不透明迷雾覆盖的 chunk 不物化/不绘制;
            // 关闭迷雾开关时返回 null 解除过滤。
            exploredFilter: () => (fogEnabledRef.current && fog ? fog.exploredChunks : null),
          });
          loaderRef.current = loader;
          finder = new PathFinder(loader, info.width, info.height);
              fog = new FogOfWar(info.width, info.height);
              fogRenderer = new FogRenderer(fog);
              fogRendererRef.current = fogRenderer;
              fogRenderer.layer.visible = fogEnabledRef.current;
              fogLayer.addChild(fogRenderer.layer);
              const mmCanvas = minimapCanvasRef.current;
              if (mmCanvas) {
                minimap?.destroy();
                minimap = new Minimap({
                  canvas: mmCanvas,
                  mapTiles: { w: info.width, h: info.height },
                  onNavigate: (wx, wy) => controller?.centerOn(wx, wy),
                });
              }
          controller.onViewportChange = (rect) => {
                loader?.update(rect);
                minimap?.setViewport(rect);
              };
          controller.onStatus = (s) => {
            viewStatus.zoom = s.zoom;
            viewStatus.visible = s.visibleChunkCount;
          };
          controller.attach(app.canvas, host);
          controller.fitMap(); // 触发首次 loader.update,自动请求可见 chunk(T2 DoD)
          loader.startPreload();
        } else {
          // 重连后:补发预载并按当前视口重新评估(在途请求已按可重试错误回收)。
          loader?.startPreload();
          loader?.update(controller.getRect());
          // T4(§6.3 已知限制):迷雾不持久化,断线重连全量重置为 Hidden。
          if (fog && fogRenderer) {
            const dirty = fog.reset();
            if (dirty) {
              fogRenderer.applyDirty(dirty);
            }
            if (playerPos.placed) {
              const reexpand = fog.updateVisibility(playerPos.x, playerPos.y, VISION_RADIUS_TILES);
              if (reexpand) {
                fogRenderer.applyDirty(reexpand);
              }
            }
          }
          // 迷雾重置后重新应用迷雾裁剪(M4 性能修复)。
          loader?.update(controller.getRect());
        }
        // M6: 设置势力颜色映射
        if (factionOverlay && info.factions.length > 0) {
          factionOverlay.setFactions(info.factions);
        }
        // M7 fix #15: 城池描边也需要势力色板(owner 归属按势力着色)。
        if (cityOverlay) {
          cityOverlay.setFactions(info.factions);
        }
        setMapReady(true);
      };
      // M6: ChunkUpdate → 更新势力覆盖层
      client.onChunkUpdate = (cx, cy, tileData) => {
        if (disposed || !factionOverlay) return;
        // M6 §7.2 tile_data 布局:[local_x:u8, local_y:u8, owner:u32 LE, ...] 每 tile 6 字节;
        // owner 即占地玩家的 faction_id(无势力为 0),全局坐标 = chunk 原点 + 局部坐标。
        const dv = new DataView(tileData.buffer, tileData.byteOffset, tileData.byteLength);
        let off = 0;
        while (off + 6 <= tileData.length) {
          const gx = cx * CHUNK_SIZE + tileData[off];
          const gy = cy * CHUNK_SIZE + tileData[off + 1];
          const owner = dv.getUint32(off + 2, true);
          factionOverlay.setTileOwner(gx, gy, owner);
          off += 6;
        }
      };

      client.onEntityData = (entities) => {
        // M7: 更新城池覆盖层
        if (cityOverlay) {
          cityOverlay.updateEntities(entities as Entity[]);
        }
        if (disposed) {
          return;
        }
        for (const raw of entities) {
          const ent = raw as Entity;
          if (ent && typeof ent.id === "number") {
            entityMap.set(ent.id, ent); // 按 id 合并(§6.4 增量更新)
            if (!playerPos.placed && ent.kind === "spawn") {
              spawnPlayerAt(ent.x, ent.y); // §7.1:玩家落位于首个出生点
            }
          }
        }
        redrawEntities();
      };
      // 服务端行军裁决(§5.2 MoveResult):status=0 拒绝 → 回滚乐观行军。
      client.onMoveResult = (payload) => {
        if (disposed) {
          return;
        }
        if (payload.length > 0 && payload[0] === 0) {
          cancelMarch();
          pathOverlay?.clear();
          showToast("服务器拒绝了本次行军");
        }
      };
      // M7 fix #13/#14: 攻城结算 → 按 entity_id 更新本地实体状态与城池覆盖层。
      client.onCityCaptureResult = (result) => {
        if (disposed) {
          return;
        }
        const ent = entityMap.get(result.entityId);
        if (ent) {
          ent.owner = result.owner;
          ent.props = {
            ...ent.props,
            hp: String(result.hp),
            garrison: String(result.garrison),
          };
          cityOverlay?.updateEntity(ent);
          redrawEntities();
        }
        const labels = ["占领成功", "防守成功", "已是己方城池", "城池摧毁并占领", "目标不是城池"];
        showToast(`攻城结算:${labels[result.result] ?? `未知(${result.result})`}`);
      };
      client.onError = (err) => {
        console.error("[GameCanvas] WebSocket 错误:", err);
        if (!disposed) {
          setError(err.message);
        }
      };
      unsubState = client.addStateListener(setStatus);
      client.connect(1);

      // HUD:定时刷新(避免高频 setState)。
      hudTimer = window.setInterval(() => {
        if (!loader) {
          return;
        }
        minimap?.refreshTerrain(loader, loader.loadedCount);
        setHud({
          zoom: viewStatus.zoom,
          visible: viewStatus.visible,
          textured: loader.texturedCount,
          loaded: loader.loadedCount,
          total: loader.totalChunks,
          entities: entityMap.size,
          fps: Math.round(app.ticker.FPS),
        });
      }, 1000);
    })().catch((err) => {
      console.error(err);
      if (!disposed) {
        setError(err instanceof Error ? err.message : String(err));
      }
    });

    return () => {
      disposed = true;
      loaderRef.current = null;
      controllerRef.current = null;
      fogRendererRef.current = null;
      unsubState?.();
      client.close();
      chunkSource?.dispose();
      window.clearInterval(hudTimer);
      window.clearTimeout(toastTimer);
      cancelMarch();
      minimap?.destroy();
      fogRenderer?.destroy();
      pathOverlay?.destroy();
      factionOverlay?.destroy();
      cityOverlay?.destroy();
      controller?.destroy();
      loader?.dispose();
      chunkRenderer?.destroy();
      app.destroy(true, { children: true });
      host.innerHTML = "";
    };
  }, [target]);

  return (
    <div style={{ position: "relative", flex: 1, minHeight: 0 }}>
      <div ref={hostRef} style={{ position: "absolute", inset: 0, overflow: "hidden" }} />
      <div style={toolbarStyle}>
        <span
          style={{
            display: "inline-block",
            width: 8,
            height: 8,
            borderRadius: "50%",
            background: STATE_COLOR[status],
          }}
        />
        <span style={{ color: "#c9d1d9" }}>{STATE_TEXT[status]}</span>
        <input
          value={draftUrl}
          onChange={(e) => setDraftUrl(e.target.value)}
          spellCheck={false}
          style={{
            width: 220,
            background: "#0d1117",
            border: "1px solid #30363d",
            borderRadius: 3,
            color: "#c9d1d9",
            fontSize: 12,
            padding: "2px 6px",
          }}
        />
        <button
          onClick={() => reconnect(draftUrl)}
          style={{
            background: "#21262d",
            border: "1px solid #30363d",
            borderRadius: 3,
            color: "#c9d1d9",
            fontSize: 12,
            padding: "2px 10px",
            cursor: "pointer",
          }}
        >
          {status === "connected" || status === "connecting" ? "重连" : "连接"}
        </button>
        <label
          style={{ color: "#8b949e", display: "flex", gap: 4, alignItems: "center", cursor: "pointer" }}
          title="关闭后揭开全图迷雾(调试验证用)"
        >
          <input type="checkbox" checked={fogEnabled} onChange={(e) => toggleFog(e.target.checked)} />
          迷雾
        </label>
        <span style={{ color: "#8b949e" }}>右键点击地图行军</span>
      </div>
      {!mapReady && (
        <div style={overlayStyle}>
          {error && status !== "reconnecting" ? (
            <span style={{ color: "#ff7b72" }}>连接失败:{error}</span>
          ) : (
            <span>{STATE_TEXT[status] === "未连接" ? "初始化…" : `正在连接模拟服务端:${target.url}`}</span>
          )}
          {status === "reconnecting" && <span style={{ color: "#d29922" }}>连接失败将自动重试</span>}
        </div>
      )}
      {mapReady && status === "reconnecting" && <div style={bannerStyle}>连接断开,正在自动重连…</div>}
      {hud && (
        <div style={hudStyle}>
          缩放 ×{hud.zoom.toFixed(2)} · 可见 chunk {hud.visible} · 驻留纹理 {hud.textured} · 数据{" "}
          {hud.loaded}/{hud.total} · 实体 {hud.entities} · {hud.fps} fps
          {playerTile && (
            <>
              {" "}
              · 玩家 ({playerTile.x},{playerTile.y})
            </>
          )}
        </div>
      )}
      <div
        style={{
          position: "absolute",
          right: 8,
          bottom: 8,
          border: "1px solid #30363d",
          borderRadius: 4,
          background: "#0d1117",
          lineHeight: 0,
          zIndex: 2,
          visibility: mapReady ? "visible" : "hidden",
        }}
      >
        <canvas
          ref={minimapCanvasRef}
          width={200}
          height={150}
          style={{ display: "block", cursor: "crosshair" }}
        />
      </div>
      {toast && <div style={toastStyle}>{toast}</div>}
    </div>
  );
}