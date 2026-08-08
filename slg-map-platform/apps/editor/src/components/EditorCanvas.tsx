// PixiJS 画布宿主组件（M1 §6/§7/§8,M2 §4 多图层,M2-T2 选区流）:
// React 只负责挂载,PixiJS 对象在 useEffect 中创建、cleanup 中销毁（§11 禁令 8）。

import { useEffect, useRef, useState } from "react";
import { PixiApp } from "../canvas/PixiApp";
import {
  isEditableTarget,
  ViewportController,
} from "../canvas/ViewportController";
import type { TileCoord } from "../canvas/ViewportController";
import type { ViewportStatus } from "../canvas/ViewportController";
import { CommandStack } from "../document/Command";
import type { Command } from "../document/Command";
import {
  PlaceEntityCommand,
  RemoveEntityCommand,
  UpdateEntityCommand,
} from "../document/EntityCommand";
import { RegionBrushCommand } from "../document/RegionBrushCommand";
import type { EntityDocument } from "../document/EntityDocument";
import { ENTITY_REGISTRY } from "../document/EntityRegistry";
import type { FillableLayer } from "../document/FillCommand";
import type { LayerKind, LayerState } from "../document/LayerManager";
import { MagicWandCommand } from "../document/MagicWandCommand";
import type { TileRef } from "../document/MagicWandCommand";
import type {
  AffectedChunk,
  ChunkCoord,
  MapDocument,
  TileRect,
} from "../document/MapDocument";
import { MagicWandTool } from "../tools/MagicWandTool";
import type { HeightBrushConfig } from "../tools/HeightBrushTool";
import { HeightBrushTool } from "../tools/HeightBrushTool";
import { HeightCommand } from "../document/HeightCommand";
import type { ResourceSprayConfig } from "../tools/ResourceSprayTool";
import { ResourceSprayTool } from "../tools/ResourceSprayTool";
import { ResourceCommand } from "../document/ResourceCommand";
import { PointSelectTool } from "../tools/PointSelectTool";
import { CHUNK_SIZE } from "../utils/constants";

/** M2-T2:选择工具模式（矩形选择 / 魔棒）。 */
export type ToolMode = "rect" | "wand" | "select" | "entity" | "region" | "height" | "spray";

/** M2-T1/T2:App 层经注册获得的命令式 API（重绘必须经由内部 PixiApp）。 */
export interface EditorApi {
  undo: () => void;
  redo: () => void;
  /** 对选区 tiles 的活跃图层应用值（MagicWandCommand,可 undo）。 */
  applyTiles: (tiles: TileRef[], value: number) => void;
  /** M2-T3:执行通用命令(实体命令自动刷新实体渲染)。 */
  execute: (cmd: Command) => void;
  /** M2-T3:全量重绘实体。 */
  refreshEntities: () => void;
  clearSelection: () => void;
  /** M2-T5:小地图导航——把指定世界坐标点移到视口中心。 */
  navigateTo: (worldX: number, worldY: number) => void;
}

interface EditorCanvasProps {
  doc: MapDocument;
  gridVisible: boolean;
  /** 当前活跃图层（M2 T0b）:选区操作只影响该层。 */
  activeLayer: LayerKind;
  /** 图层可见性/透明度状态（M2 §4.1）。 */
  layers: LayerState[];
  /** M2-T1:命令栈由 App 持有（与 Toolbar 撤销/重做共享）。 */
  commandStack: CommandStack;
  /** M2-T2:选择工具模式。 */
  toolMode: ToolMode;
  /** M2-T1:execute/undo/redo 后通知 App 刷新历史状态。 */
  onHistoryChange?: (canUndo: boolean, canRedo: boolean) => void;
  /** M2-T2:选区变化（null = 无选区）。 */
  onSelectionChange?: (tiles: TileRef[] | null) => void;
  /** M2-T1/T2:注册/注销命令式 API（Toolbar 与选区面板经 App 调用）。 */
  registerEditorApi?: (api: EditorApi | null) => void;
  onStatus?: (status: ViewportStatus) => void;
  /** M2-T3:实体文档。 */
  entityDocument?: EntityDocument | null;
  /** M2-T3:entity 模式要放置的实体类型 key(null = 仅点选)。 */
  entityTypeKey?: string | null;
  /** M2-T3:选中实体 id。 */
  selectedEntityId?: string | null;
  /** M2-T3:实体选中变化(null = 取消)。 */
  onSelectEntity?: (id: string | null) => void;
  /** M2-T4:区划笔刷尺寸(1/3/5)与当前 region_id。 */
  brushSize?: number;
  regionValue?: number;
  /** M2-T6:点选模式显示活跃层 tile 值(null = 清除)。 */
  onTileInspect?: (info: string | null) => void;
  /** M14-T0:高度笔刷配置。 */
  heightBrushConfig?: HeightBrushConfig;
  /** M14-T1:资源喷涂配置。 */
  sprayConfig?: ResourceSprayConfig;
  /** M14-T2:热力图开关。 */
  heatmapVisible?: boolean;
  /** M9:移速覆盖层开关。 */
  moveCostVisible?: boolean;
}

/** TileRect → TileRef[]（全局矩形按 chunk 拆分）。 */
function rectToTiles(rect: TileRect): TileRef[] {
  const tiles: TileRef[] = [];
  for (let y = rect.y; y < rect.y + rect.h; y++) {
    for (let x = rect.x; x < rect.x + rect.w; x++) {
      const cx = Math.floor(x / CHUNK_SIZE);
      const cy = Math.floor(y / CHUNK_SIZE);
      tiles.push({ cx, cy, tx: x - cx * CHUNK_SIZE, ty: y - cy * CHUNK_SIZE });
    }
  }
  return tiles;
}

function tileKey(t: TileRef): string {
  return `${t.cx},${t.cy},${t.tx},${t.ty}`;
}

/** 合并选区（去重;Shift+拖拽追加,§7.1）。 */
function mergeTiles(a: TileRef[], b: TileRef[]): TileRef[] {
  const seen = new Set(a.map(tileKey));
  const out = [...a];
  for (const t of b) {
    const k = tileKey(t);
    if (!seen.has(k)) {
      seen.add(k);
      out.push(t);
    }
  }
  return out;
}

export function EditorCanvas({
  doc,
  gridVisible,
  activeLayer,
  layers,
  commandStack,
  toolMode,
  onHistoryChange,
  onSelectionChange,
  registerEditorApi,
  onStatus,
  entityDocument,
  entityTypeKey,
  selectedEntityId,
  onSelectEntity,
  brushSize = 1,
  regionValue = 0,
  onTileInspect,
  heightBrushConfig,
  sprayConfig,
  heatmapVisible,
  moveCostVisible,
}: EditorCanvasProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<PixiApp | null>(null);
  const controllerRef = useRef<ViewportController | null>(null);
  const gridVisibleRef = useRef(gridVisible);
  const activeLayerRef = useRef(activeLayer);
  const layersRef = useRef(layers);
  const toolModeRef = useRef(toolMode);
  const selectionTilesRef = useRef<TileRef[]>([]);
  const entityDocRef = useRef<EntityDocument | null>(entityDocument ?? null);
  const entityTypeKeyRef = useRef<string | null>(entityTypeKey ?? null);
  const selectedEntityIdRef = useRef<string | null>(selectedEntityId ?? null);
  const onSelectEntityRef = useRef(onSelectEntity);
  const onTileInspectRef = useRef(onTileInspect);
  const brushSizeRef = useRef(brushSize);
  const regionValueRef = useRef(regionValue);
  const heightBrushConfigRef = useRef(heightBrushConfig);
  const sprayConfigRef = useRef(sprayConfig);
  const heatmapVisibleRef = useRef(heatmapVisible);
  const moveCostVisibleRef = useRef(moveCostVisible);
  const [initError, setInitError] = useState("");

  // M2-T1:命令栈归属 App,此处保持最新引用（重载地图时 App 换新栈）,
  // 避免 mount 闭包捕获旧栈。
  const commandStackRef = useRef(commandStack);
  const onHistoryChangeRef = useRef(onHistoryChange);
  const onSelectionChangeRef = useRef(onSelectionChange);
  const registerEditorApiRef = useRef(registerEditorApi);
  useEffect(() => {
    commandStackRef.current = commandStack;
  }, [commandStack]);
  useEffect(() => {
    activeLayerRef.current = activeLayer;
  }, [activeLayer]);
  useEffect(() => {
    onHistoryChangeRef.current = onHistoryChange;
    onSelectionChangeRef.current = onSelectionChange;
    registerEditorApiRef.current = registerEditorApi;
  }, [onHistoryChange, onSelectionChange, registerEditorApi]);
  useEffect(() => {
    toolModeRef.current = toolMode;
    viewRef.current?.selectionOverlay.setMode(toolMode);
  }, [toolMode]);
  useEffect(() => {
    entityTypeKeyRef.current = entityTypeKey ?? null;
  }, [entityTypeKey]);
  useEffect(() => {
    brushSizeRef.current = brushSize;
    regionValueRef.current = regionValue;
  }, [brushSize, regionValue]);
  useEffect(() => {
    heightBrushConfigRef.current = heightBrushConfig;
  }, [heightBrushConfig]);
  useEffect(() => {
    sprayConfigRef.current = sprayConfig;
  }, [sprayConfig]);
  useEffect(() => {
    heatmapVisibleRef.current = heatmapVisible;
    viewRef.current?.heatmapRenderer.setEnabled(heatmapVisible ?? false);
    viewRef.current?.render();
  }, [heatmapVisible]);
  useEffect(() => {
    moveCostVisibleRef.current = moveCostVisible;
    viewRef.current?.moveCostOverlay.setEnabled(moveCostVisible ?? false);
    viewRef.current?.render();
  }, [moveCostVisible]);
  useEffect(() => {
    onSelectEntityRef.current = onSelectEntity;
    onTileInspectRef.current = onTileInspect;
  }, [onSelectEntity, onTileInspect]);
  // M2-T3:entityDocument 变化(重载地图)→ 全量重绘实体。
  useEffect(() => {
    entityDocRef.current = entityDocument ?? null;
    const view = viewRef.current;
    if (view) {
      view.entityRenderer.setEntities(
        entityDocument ? entityDocument.getAll() : [],
      );
      view.render();
    }
  }, [entityDocument]);
  // M2-T3:选中实体高亮同步。
  useEffect(() => {
    selectedEntityIdRef.current = selectedEntityId ?? null;
    const view = viewRef.current;
    if (view) {
      view.entityRenderer.setSelected(selectedEntityId ?? null);
      view.render();
    }
  }, [selectedEntityId]);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) {
      return;
    }
    let disposed = false;
    let view: PixiApp | null = null;
    let controller: ViewportController | null = null;
    let removeKeydown: (() => void) | null = null;

    (async () => {
      try {
        const v = new PixiApp();
        await v.init(host);
        if (disposed) {
          v.destroy();
          return;
        }
        view = v;
        viewRef.current = v;
        v.setDocument(doc);
        v.entityRenderer.setEntities(
          entityDocRef.current ? entityDocRef.current.getAll() : [],
        );
        // 初始图层可见性/透明度（§4.1）。
        for (const layer of layersRef.current) {
          v.setLayerVisible(layer.kind, layer.visible);
          v.setLayerOpacity(layer.kind, layer.opacity);
        }
        v.regionOverlay.setEnabled(
          layersRef.current.find((l) => l.kind === "region")?.visible ?? true,
        );
        const c = new ViewportController(v, doc.info, onStatus);
        c.attach(host);
        controller = c;
        controllerRef.current = c;
        v.gridOverlay.setEnabled(gridVisibleRef.current);
        v.selectionOverlay.attach(host, c);
        v.selectionOverlay.setMode(toolModeRef.current);

        // M2-T1:命令栈由 App 传入（与 Toolbar 撤销/重做共享）。
        const stack = commandStackRef.current;
        const notifyHistory = () => {
          onHistoryChangeRef.current?.(stack.canUndo(), stack.canRedo());
        };
        const redrawChunks = (affected: AffectedChunk[]) => {
          const coords: ChunkCoord[] = affected.map(({ cx, cy }) => ({
            cx,
            cy,
          }));
          v.updateChunks(coords, doc);
          // M2-T4:chunk 数据变化后重绘区划边界(禁令 6:不缓存)。
          c.refreshRegionOverlay();
        };

        // M2-T2:选区状态（矩形/魔棒统一为 tile 集合,§7.1/§7.2）。
        const applySelection = (tiles: TileRef[]) => {
          selectionTilesRef.current = tiles;
          v.selectionOverlay.setHighlightTiles(tiles);
          onSelectionChangeRef.current?.(tiles.length > 0 ? tiles : null);
        };
        const cancelSelection = () => {
          v.selectionOverlay.clearAll();
          applySelection([]);
        };

        // 矩形选区确认（M2-T2:由 M1"立即填充"改为"选区 + 面板操作"）。
        v.selectionOverlay.setOnSelectionEnd((rect, additive) => {
          const tiles = additive
            ? mergeTiles(selectionTilesRef.current, rectToTiles(rect))
            : rectToTiles(rect);
          v.selectionOverlay.clear();
          applySelection(tiles);
        });

        // 魔棒点击（§7.2）:BFS 选择同值区域（可跨 chunk）。
        v.selectionOverlay.setOnWandClick((tile, additive) => {
          const layer = activeLayerRef.current;
          if (layer === "entity") {
            return;
          }
          const wand = new MagicWandTool(0, 4);
          const hit = wand.onMouseDown(tile, doc, layer).tiles;
          const tiles = additive
            ? mergeTiles(selectionTilesRef.current, hit)
            : hit;
          v.selectionOverlay.clear();
          applySelection(tiles);
        });

        // M2-T3:实体渲染刷新(全量重建,实体数量小代价可忽略)。
        const refreshEntities = (): void => {
          const ed = entityDocRef.current;
          v.entityRenderer.setEntities(ed ? ed.getAll() : []);
          v.entityRenderer.setSelected(selectedEntityIdRef.current);
          v.render();
        };

        // M2-T3:通用命令执行入口——实体命令刷新实体渲染。
        const executeCommand = (cmd: Command): void => {
          stack.execute(cmd, doc);
          if (
            cmd instanceof PlaceEntityCommand ||
            cmd instanceof RemoveEntityCommand ||
            cmd instanceof UpdateEntityCommand
          ) {
            refreshEntities();
          }
          notifyHistory();
        };

        // M2-T3/T6:点击分发——select 模式仅点选,entity 模式放置。
        const pointSelect = new PointSelectTool();
        v.selectionOverlay.setOnTileClick((tile) => {
          const ed = entityDocRef.current;
          if (!ed) {
            return;
          }
          const hitId = pointSelect.pick(ed, tile.x, tile.y);
          if (
            hitId &&
            (toolModeRef.current === "entity" ||
              activeLayerRef.current === "entity")
          ) {
            onSelectEntityRef.current?.(hitId);
            return;
          }
          if (toolModeRef.current === "select") {
            // M2-T6:无实体命中或非 entity 层 → 显示活跃层 tile 值。
            onSelectEntityRef.current?.(null);
            const layer = activeLayerRef.current;
            const value = PointSelectTool.tileValue(doc, layer, tile.x, tile.y);
            onTileInspectRef.current?.(
              value === null
                ? `(${tile.x}, ${tile.y}) ${layer}: —`
                : `(${tile.x}, ${tile.y}) ${layer} = ${value}`,
            );
            return;
          }
          const typeKey = entityTypeKeyRef.current;
          if (typeKey === null) {
            onSelectEntityRef.current?.(null);
            return;
          }
          const def = ENTITY_REGISTRY[typeKey];
          if (!def) {
            return;
          }
          if (!ed.canPlace(def.kind, typeKey, tile.x, tile.y)) {
            // 碰撞/越界反馈:footprint 短暂高亮。
            const flash: TileRef[] = [];
            for (let dy = 0; dy < def.footprint.h; dy++) {
              for (let dx = 0; dx < def.footprint.w; dx++) {
                const gx = tile.x + def.footprint.offsetX + dx;
                const gy = tile.y + def.footprint.offsetY + dy;
                const cx = Math.floor(gx / CHUNK_SIZE);
                const cy = Math.floor(gy / CHUNK_SIZE);
                flash.push({
                  cx,
                  cy,
                  tx: gx - cx * CHUNK_SIZE,
                  ty: gy - cy * CHUNK_SIZE,
                });
              }
            }
            const prev = selectionTilesRef.current;
            v.selectionOverlay.setHighlightTiles(flash);
            v.render();
            window.setTimeout(() => {
              if (!disposed) {
                v.selectionOverlay.setHighlightTiles(prev);
                v.render();
              }
            }, 300);
            return;
          }
          // M7 fix #11: Luoyang is unique map-wide (M7 prohibition 4) — confirm duplicates.
          if (
            typeKey === "city_luoyang" &&
            ed.getAll().some((e) => e.typeKey === "city_luoyang") &&
            !window.confirm(
              "Luoyang is unique map-wide (M7 prohibition 4), but a Luoyang entity already exists. Place a duplicate anyway?",
            )
          ) {
            return;
          }
          executeCommand(
            new PlaceEntityCommand(ed, def.kind, typeKey, tile.x, tile.y),
          );
        });

        // M2-T4:区划笔刷——点击/拖拽 = 一笔一命令(可 undo,§6.2)。
        let brushStroke: TileRef[] = [];
        const brushSeen = new Set<string>();
        const addBrushTile = (tile: TileCoord): void => {
          const size = Math.max(1, brushSizeRef.current);
          const half = size >> 1;
          for (let dy = -half; dy < size - half; dy++) {
            for (let dx = -half; dx < size - half; dx++) {
              const gx = tile.x + dx;
              const gy = tile.y + dy;
              // 边界检查用全图坐标,与 chunk 归属无关(§6.2)。
              if (
                gx < 0 ||
                gy < 0 ||
                gx >= doc.info.width ||
                gy >= doc.info.height
              ) {
                continue;
              }
              const cx = Math.floor(gx / CHUNK_SIZE);
              const cy = Math.floor(gy / CHUNK_SIZE);
              const tx = gx - cx * CHUNK_SIZE;
              const ty = gy - cy * CHUNK_SIZE;
              const key = `${cx},${cy},${tx},${ty}`;
              if (brushSeen.has(key)) {
                continue;
              }
              brushSeen.add(key);
              brushStroke.push({ cx, cy, tx, ty });
            }
          }
        };
        v.selectionOverlay.setOnBrushTile((tile) => addBrushTile(tile));
        v.selectionOverlay.setOnBrushEnd(() => {
          const tiles = brushStroke;
          brushStroke = [];
          brushSeen.clear();
          if (tiles.length === 0) {
            return;
          }
          if (toolModeRef.current === "spray") {
            const config = sprayConfigRef.current;
            if (!config) return;
            const tool = new ResourceSprayTool();
            for (const tile of tiles) {
              const gx = tile.cx * 64 + tile.tx;
              const gy = tile.cy * 64 + tile.ty;
              const sprayTiles = tool.computeTiles({ x: gx, y: gy }, config, doc);
              if (sprayTiles.length > 0) {
                const affected = stack.execute(
                  new ResourceCommand(sprayTiles, config.resourceType, config.level, config.mode),
                  doc,
                );
                redrawChunks(affected);
              }
            }
            notifyHistory();
          } else if (toolModeRef.current === "height") {
            const config = heightBrushConfigRef.current;
            if (!config) return;
            const tool = new HeightBrushTool();
            for (const tile of tiles) {
              const gx = tile.cx * 64 + tile.tx;
              const gy = tile.cy * 64 + tile.ty;
              const deltas = tool.computeDeltas({ x: gx, y: gy }, config, doc);
              if (deltas.length > 0) {
                const affected = stack.execute(new HeightCommand(deltas), doc);
                redrawChunks(affected);
              }
            }
            notifyHistory();
          } else {
            const affected = stack.execute(
              new RegionBrushCommand(tiles, regionValueRef.current),
              doc,
            );
            redrawChunks(affected);
            notifyHistory();
          }
        });

        // 选区面板操作（填充/清除）经此进入命令栈 → 支持 undo（T2 DoD）。
        const applyTiles = (tiles: TileRef[], value: number): void => {
          const layer = activeLayerRef.current;
          if (tiles.length === 0 || layer === "entity") {
            return;
          }
          const affected = stack.execute(
            new MagicWandCommand(tiles, layer as FillableLayer, value),
            doc,
          );
          redrawChunks(affected);
          notifyHistory();
        };

        // M2-T1:把 undo/redo 暴露给 App（Toolbar 按钮）;重绘必须经由 v.updateChunks。
        const runUndo = (): boolean => {
          const affected = stack.undo(doc);
          if (!affected) {
            return false;
          }
          redrawChunks(affected);
          notifyHistory();
          return true;
        };
        const runRedo = (): boolean => {
          const affected = stack.redo(doc);
          if (!affected) {
            return false;
          }
          redrawChunks(affected);
          notifyHistory();
          return true;
        };
        registerEditorApiRef.current?.({
          undo: runUndo,
          redo: runRedo,
          applyTiles,
          execute: executeCommand,
          refreshEntities,
          clearSelection: cancelSelection,
          navigateTo: (wx, wy) => controllerRef.current?.centerOn(wx, wy),
        });

        // undo/redo: Ctrl+Z 撤销,Ctrl+Y / Ctrl+Shift+Z 重做;Escape 取消选区（M2-T2）。
        const onKeyDown = (e: KeyboardEvent) => {
          if (e.key === "Escape" && !isEditableTarget(e.target)) {
            cancelSelection();
            onSelectEntityRef.current?.(null);
            onTileInspectRef.current?.(null);
            return;
          }
          if (!(e.ctrlKey || e.metaKey) || isEditableTarget(e.target)) {
            return;
          }
          const key = e.key.toLowerCase();
          if (key === "y" || (key === "z" && e.shiftKey)) {
            if (runRedo()) {
              e.preventDefault();
            }
          } else if (key === "z") {
            if (runUndo()) {
              e.preventDefault();
            }
          }
        };
        window.addEventListener("keydown", onKeyDown);
        removeKeydown = () => window.removeEventListener("keydown", onKeyDown);
      } catch (err) {
        if (!disposed) {
          setInitError(String(err));
        }
      }
    })();

    return () => {
      disposed = true;
      registerEditorApiRef.current?.(null);
      removeKeydown?.();
      view?.selectionOverlay.detach();
      controller?.detach();
      view?.destroy();
      viewRef.current = null;
      controllerRef.current = null;
    };
  }, [doc, onStatus]);

  useEffect(() => {
    gridVisibleRef.current = gridVisible;
    viewRef.current?.gridOverlay.setEnabled(gridVisible);
  }, [gridVisible]);

  // 图层状态变化 → 同步可见性/透明度（M2 §4.1）。
  useEffect(() => {
    layersRef.current = layers;
    const view = viewRef.current;
    if (!view) {
      return;
    }
    for (const layer of layers) {
      view.setLayerVisible(layer.kind, layer.visible);
      view.setLayerOpacity(layer.kind, layer.opacity);
    }
    view.regionOverlay.setEnabled(
      layers.find((l) => l.kind === "region")?.visible ?? true,
    );
  }, [layers]);

  return (
    <div className="relative flex-1 overflow-hidden">
      <div ref={hostRef} className="absolute inset-0" />
      {initError && (
        <p className="absolute inset-x-0 top-2 text-center text-sm text-red-400">
          {initError}
        </p>
      )}
    </div>
  );
}