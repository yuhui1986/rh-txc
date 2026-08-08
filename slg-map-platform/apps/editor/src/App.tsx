import { useCallback, useEffect, useRef, useState } from "react";
import {
  loadEntities,
  loadFactions,
  loadMapPkg,
  saveEntities,
  sandboxTick as invokeSandboxTick,
} from "./ipc/commands";
import type { FactionWire } from "./ipc/types";
import { editorToWire, parseEntityId, wireToEditor } from "./document/entityWire";
import { MapDocument } from "./document/MapDocument";
import { CommandStack } from "./document/Command";
import { RemoveEntityCommand, UpdateEntityCommand } from "./document/EntityCommand";
import { EntityDocument } from "./document/EntityDocument";
import { ENTITY_REGISTRY } from "./document/EntityRegistry";
import type { TileRef } from "./document/MagicWandCommand";
import { LayerManager } from "./document/LayerManager";
import type { LayerKind, LayerState } from "./document/LayerManager";
import type { ViewportStatus } from "./canvas/ViewportController";
import { isEditableTarget } from "./canvas/ViewportController";
import { EntityInspector } from "./components/EntityInspector";
import { RegionPicker } from "./components/RegionPicker";
import { EditorCanvas } from "./components/EditorCanvas";
import type { EditorApi, ToolMode } from "./components/EditorCanvas";
import { FillValuePicker } from "./components/FillValuePicker";
import { Minimap } from "./components/Minimap";
import { LayerPanel } from "./components/LayerPanel";
import { SelectionPanel } from "./components/SelectionPanel";
import { StatusBar } from "./components/StatusBar";
import { Toolbar } from "./components/Toolbar";
import { ExportButton } from "./components/ExportButton";
import { GeneratePanel } from "./components/GeneratePanel";
import { ValidatePanel } from "./components/ValidatePanel";
import { FactionPanel } from "./components/FactionPanel";
import { VictoryPanel } from "./components/VictoryPanel";
import { EventEditor } from "./components/EventEditor";
import { PlaytestPanel } from "./components/PlaytestPanel";
import { PlaytestOverlay } from "./components/PlaytestOverlay";
import { useSandbox } from "./hooks/useSandbox";
import { WorkshopPanel } from "./components/WorkshopPanel";
import { HeightBrushPanel } from "./components/HeightBrushPanel";
import type { HeightBrushConfig } from "./tools/HeightBrushTool";
import { ResourceSprayPanel } from "./components/ResourceSprayPanel";
import type { ResourceSprayConfig } from "./tools/ResourceSprayTool";
import { BatchLevelDialog } from "./components/BatchLevelDialog";
import { ResourceHeatmapLegend } from "./components/ResourceHeatmapLegend";
import type { BatchLevelConfig } from "./tools/BatchLevelTool";
import { BatchLevelCommand } from "./document/ResourceCommand";

export default function App() {
  // pnpm tauri dev 的进程 cwd 为 apps/editor,仓库级 target/ 在 ../../。
  const [mapDir, setMapDir] = useState("../../target/test-map.pkg");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [doc, setDoc] = useState<MapDocument | null>(null);
  const [viewportStatus, setViewportStatus] = useState<ViewportStatus | null>(
    null,
  );
  const handleViewportStatus = useCallback(
    (s: ViewportStatus) => setViewportStatus(s),
    [],
  );
  const [gridVisible, setGridVisible] = useState(true);
  const toggleGrid = useCallback(() => setGridVisible((v) => !v), []);

  // M2-T1:命令栈归属 App(重载地图换新栈);Toolbar 共享 undo/redo 状态。
  const [commandStack, setCommandStack] = useState(() => new CommandStack());
  const [history, setHistory] = useState({
    canUndo: false,
    canRedo: false,
    version: 0,
  });
  const editorApiRef = useRef<EditorApi | null>(null);
  // M2-T5:version 随每次命令递增,驱动小地图节流重绘。
  const handleHistoryChange = useCallback(
    (canUndo: boolean, canRedo: boolean) =>
      setHistory((h) => ({ canUndo, canRedo, version: h.version + 1 })),
    [],
  );
  const registerEditorApi = useCallback((api: EditorApi | null) => {
    editorApiRef.current = api;
  }, []);

  // M2-T3:实体文档/放置种类/选中实体。
  const [entityDoc, setEntityDoc] = useState(() => new EntityDocument());
  const [entityTypeKey, setEntityTypeKey] = useState<string>(
    () => Object.keys(ENTITY_REGISTRY)[0],
  );
  const [selectedEntityId, setSelectedEntityId] = useState<string | null>(null);
  // M6 修复(P0-3):势力列表供 EntityInspector 归属选择;势力面板浮动开关。
  const [factions, setFactions] = useState<FactionWire[]>([]);
  const [factionPanelOpen, setFactionPanelOpen] = useState(false);
  // M10: 试玩模式
  const sandbox = useSandbox();
  const [victoryPanelOpen, setVictoryPanelOpen] = useState(false);
  const [eventEditorOpen, setEventEditorOpen] = useState(false);
  const [workshopOpen, setWorkshopOpen] = useState(false);
  const [sprayConfig, setSprayConfig] = useState<ResourceSprayConfig>({
    resourceType: 1, level: 5, radius: 2, mode: "paint",
  });
  const [batchDialogOpen, setBatchDialogOpen] = useState(false);
  const [heatmapVisible, setHeatmapVisible] = useState(false);
  const [moveCostVisible, setMoveCostVisible] = useState(false);
  const [heightBrushConfig, setHeightBrushConfig] = useState<HeightBrushConfig>({
    mode: "raise", radius: 3, intensity: 10, falloff: "smooth",
  });
  // M2-T6:点选模式状态栏 tile 值显示。
  const [tileInfo, setTileInfo] = useState<string | null>(null);

  // M2-T4:区划列表(M2 无独立 Region 表,仅 UI 层维护已知 ID)+ 笔刷尺寸。
  const [regionIds, setRegionIds] = useState<number[]>([1, 2, 3]);
  const [brushSize, setBrushSize] = useState(3);
  const handleAddRegion = () => {
    const next = Math.min(65535, Math.max(0, ...regionIds) + 1);
    if (!regionIds.includes(next)) {
      setRegionIds([...regionIds, next]);
    }
    setRegionValue(next);
  };
  const selectedEntity = selectedEntityId
    ? (entityDoc.get(selectedEntityId) ?? null)
    : null;
  const handleUpdateOwner = (id: string, owner: number) => {
    editorApiRef.current?.execute(
      new UpdateEntityCommand(entityDoc, id, { props: { owner } }),
    );
  };
  // M7 fix #10: city property edits go through UpdateEntityCommand too (undoable).
  const handleUpdateProps = (id: string, props: Record<string, string>) => {
    editorApiRef.current?.execute(
      new UpdateEntityCommand(entityDoc, id, { props }),
    );
  };

  // M2-T6:Delete 删除选中实体(RemoveEntityCommand,可 undo);V 切换点选模式。
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditableTarget(e.target)) {
        return;
      }
      if (
        (e.key === "v" || e.key === "V") &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey
      ) {
        setToolMode("select");
        return;
      }
      if (e.key !== "Delete" || !selectedEntityId) {
        return;
      }
      editorApiRef.current?.execute(
        new RemoveEntityCommand(entityDoc, selectedEntityId),
      );
      setSelectedEntityId(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectedEntityId, entityDoc]);

  // M2-T2:选择工具模式与当前选区(tile 集合)。
  const [toolMode, setToolMode] = useState<ToolMode>("rect");
  const [selectionTiles, setSelectionTiles] = useState<TileRef[] | null>(null);
  const handleSelectionChange = useCallback(
    (tiles: TileRef[] | null) => setSelectionTiles(tiles),
    [],
  );

  // 各图层填充值(M2 T0b):terrain 0–7,feature/resource 0–4,region u16,passability 0/1。
  const [terrainValue, setTerrainValue] = useState(0);
  const [featureValue, setFeatureValue] = useState(1);
  const [resourceValue, setResourceValue] = useState(1);
  const [regionValue, setRegionValue] = useState(1);
  const [passabilityValue, setPassabilityValue] = useState(1);

  // 图层状态(M2 §4.1):LayerManager 为唯一事实源,React 状态仅做镜像渲染。
  const layerManagerRef = useRef<LayerManager | null>(null);
  if (!layerManagerRef.current) {
    layerManagerRef.current = new LayerManager();
  }
  const layerManager = layerManagerRef.current;
  const [layerStates, setLayerStates] = useState<LayerState[]>(() =>
    layerManager.getAll(),
  );
  const handleToggleLayerVisibility = useCallback(
    (kind: LayerKind) => {
      layerManager.toggleVisibility(kind);
      setLayerStates(layerManager.getAll());
    },
    [layerManager],
  );
  const handleSetLayerActive = useCallback(
    (kind: LayerKind) => {
      layerManager.setActive(kind);
      setLayerStates(layerManager.getAll());
    },
    [layerManager],
  );
  const handleLayerOpacity = useCallback(
    (kind: LayerKind, opacity: number) => {
      layerManager.setOpacity(kind, opacity);
      setLayerStates(layerManager.getAll());
    },
    [layerManager],
  );
  const activeLayer: LayerKind = layerManager.getActive();
  const fillValue =
    activeLayer === "terrain"
      ? terrainValue
      : activeLayer === "feature"
        ? featureValue
        : activeLayer === "resource"
          ? resourceValue
          : activeLayer === "region"
            ? regionValue
            : activeLayer === "passability"
              ? passabilityValue
              : 0;

  // M2-T2:选区面板操作(填充/清除经 MagicWandCommand,可 undo)。
  const handleSelectionFill = useCallback(() => {
    if (selectionTiles) {
      editorApiRef.current?.applyTiles(selectionTiles, fillValue);
    }
  }, [selectionTiles, fillValue]);
  const handleSelectionClear = useCallback(() => {
    if (selectionTiles) {
      editorApiRef.current?.applyTiles(selectionTiles, 0);
    }
  }, [selectionTiles]);
  const handleBatchConfirm = useCallback((config: BatchLevelConfig) => {
    if (!selectionTiles || selectionTiles.length === 0) return;
    editorApiRef.current?.execute(new BatchLevelCommand(selectionTiles, config.action, config.value));
    setBatchDialogOpen(false);
  }, [selectionTiles]);

  const handleSelectionCancel = useCallback(() => {
    editorApiRef.current?.clearSelection();
  }, []);

  async function handleLoad() {
    setLoading(true);
    setError("");
    setStatus("");
    setViewportStatus(null);
    try {
      // M6 修复(P1-6):地图/实体/势力并行加载;实体/势力缺失不阻塞地图打开。
      const [result, wireEntities, wireFactions] = await Promise.all([
        loadMapPkg(mapDir.trim()),
        loadEntities(mapDir.trim()).catch(() => []),
        loadFactions(mapDir.trim()).catch(() => []),
      ]);
      const loaded = MapDocument.fromWire(result.info, result.chunks);
      setDoc(loaded);
      // M2-T1/T2/T3:新地图重置命令栈、历史状态、选区与实体文档。
      setCommandStack(new CommandStack());
      setHistory({ canUndo: false, canRedo: false, version: 0 });
      setSelectionTiles(null);
      const hydrated = new EntityDocument({
        width: loaded.info.width,
        height: loaded.info.height,
      });
      hydrated.hydrate(
        wireEntities
          .map(wireToEditor)
          .filter((e): e is NonNullable<typeof e> => e !== null),
      );
      setEntityDoc(hydrated);
      setFactions(wireFactions);
      setSelectedEntityId(null);
      setStatus(
        `Loaded ${loaded.info.chunksX * loaded.info.chunksY} chunks (` +
          `${loaded.info.width}×${loaded.info.height})`,
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }

  // M6 修复(P1-6):实体编辑结果落盘到 map.pkg entities.json。
  async function handleSaveEntities() {
    if (!doc) {
      return;
    }
    try {
      const wires = entityDoc
        .getAll()
        .map((e) => editorToWire(e, parseEntityId(e.id)));
      await saveEntities(mapDir.trim(), wires);
      setStatus(`已保存 ${wires.length} 个实体到 entities.json`);
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <div className="flex h-screen flex-col bg-zinc-900 text-zinc-100">
      <header className="flex items-center gap-3 border-b border-zinc-700 px-4 py-2">
        <h1 className="text-base font-semibold">SLG Map Editor</h1>
        <input
          className="min-w-64 flex-1 rounded border border-zinc-600 bg-zinc-800 px-2 py-1 text-sm"
          value={mapDir}
          placeholder="map.pkg 目录路径"
          onChange={(e) => setMapDir(e.target.value)}
        />
        <button
          type="button"
          className="rounded border border-zinc-600 px-3 py-1 text-sm hover:bg-zinc-700 disabled:opacity-50"
          disabled={loading}
          onClick={handleLoad}
        >
          {loading ? "加载中…" : "加载地图"}
        </button>
        <button
          type="button"
          className="rounded border border-zinc-600 px-3 py-1 text-sm hover:bg-zinc-700 disabled:opacity-50"
          disabled={!doc || loading}
          title="把实体编辑结果写回 map.pkg 的 entities.json(M6 修复 P1-6)"
          onClick={handleSaveEntities}
        >
          保存实体
        </button>
        {status && <span className="whitespace-nowrap text-sm text-zinc-300">{status}</span>}
      </header>
      <div className="flex items-center gap-2 border-b border-zinc-700 px-4 py-1.5">
        <span className="text-xs text-zinc-500">M3 管线</span>
        <GeneratePanel onGenerated={setMapDir} />
        <ValidatePanel
          mapDir={mapDir}
          onLocate={(x, y) => editorApiRef.current?.navigateTo(x, y)}
        />
        <ExportButton inputDir={mapDir} />
      </div>
      {doc && (
        <div className="flex items-center justify-between gap-4 border-b border-zinc-700 px-4 py-1.5">
          <Toolbar
            gridVisible={gridVisible}
            onToggleGrid={toggleGrid}
            canUndo={history.canUndo}
            canRedo={history.canRedo}
            onUndo={() => editorApiRef.current?.undo()}
            onRedo={() => editorApiRef.current?.redo()}
            toolMode={toolMode}
            onToolModeChange={setToolMode}
            entityTypeKey={entityTypeKey}
            onEntityTypeKeyChange={setEntityTypeKey}
          />
          {activeLayer === "entity" ? (
            <span className="text-xs text-zinc-500">
              实体层:放置/选择工具见 M2-T3/T6
            </span>
          ) : activeLayer === "region" ? (
            <RegionPicker
              regionIds={regionIds}
              selected={regionValue}
              brushSize={brushSize}
              onSelect={setRegionValue}
              onAddRegion={handleAddRegion}
              onBrushSize={setBrushSize}
            />
          ) : (
            <FillValuePicker
              layer={activeLayer}
              terrainValue={terrainValue}
              featureValue={featureValue}
              resourceValue={resourceValue}
              regionValue={regionValue}
              passabilityValue={passabilityValue}
              onTerrain={setTerrainValue}
              onFeature={setFeatureValue}
              onResource={setResourceValue}
              onRegion={setRegionValue}
              onPassability={setPassabilityValue}
            />
          )}
        </div>
      )}
      {doc ? (
        <>
          <div className="relative flex flex-1 overflow-hidden">
            <LayerPanel
              layers={layerStates}
              onToggleVisibility={handleToggleLayerVisibility}
              onSetActive={handleSetLayerActive}
              onOpacityChange={handleLayerOpacity}
            />
            <EditorCanvas
              doc={doc}
              gridVisible={gridVisible}
              activeLayer={activeLayer}
              layers={layerStates}
              commandStack={commandStack}
              toolMode={toolMode}
              onHistoryChange={handleHistoryChange}
              onSelectionChange={handleSelectionChange}
              registerEditorApi={registerEditorApi}
              onStatus={handleViewportStatus}
              entityDocument={entityDoc}
              entityTypeKey={toolMode === "entity" ? entityTypeKey : null}
              selectedEntityId={selectedEntityId}
              onSelectEntity={setSelectedEntityId}
              brushSize={brushSize}
              regionValue={regionValue}
              onTileInspect={setTileInfo}
              heightBrushConfig={heightBrushConfig}
              sprayConfig={sprayConfig}
              heatmapVisible={heatmapVisible}
              moveCostVisible={moveCostVisible}
            />
            {(toolMode === "entity" || selectedEntity) && (
              <div className="absolute bottom-[178px] right-3 z-10 w-64">
                <EntityInspector
                  entity={selectedEntity}
                  factions={factions}
                  onUpdateOwner={handleUpdateOwner}
                  onUpdateProps={handleUpdateProps}
                />
              </div>
            )}
            {/* M6 修复(P0-3):势力配置面板挂载(浮动,可折叠)。 */}
            <div className="absolute right-3 top-3 z-10 flex flex-col items-end gap-1">
              <button
                type="button"
                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
                onClick={() => setFactionPanelOpen((v) => !v)}
              >
                {factionPanelOpen ? "关闭势力面板" : "势力配置"}
              </button>
              {factionPanelOpen && (
                <div className="max-h-[70vh] w-80 overflow-y-auto">
                  <FactionPanel mapDir={mapDir} onSaved={setFactions} />
                </div>
              )}
            </div>
            {/* M10: 试玩覆盖层 */}
            {sandbox.mode === "playtest" && sandbox.snapshot && (
              <PlaytestOverlay snapshot={sandbox.snapshot} factions={factions} />
            )}
            {/* M10: 试玩控制面板 */}
            {sandbox.mode === "playtest" && sandbox.snapshot && (
              <PlaytestPanel
                snapshot={sandbox.snapshot}
                factions={factions}
                autoTick={sandbox.autoTick}
                onToggleTick={() => sandbox.setAutoTick(!sandbox.autoTick)}
                onStepTick={async () => { await invokeSandboxTick(); await sandbox.refreshSnapshot(); }}
                onReset={sandbox.reset}
                onReturnToEdit={sandbox.returnToEdit}
              />
            )}
            <Minimap
              doc={doc}
              viewport={viewportStatus}
              dataVersion={history.version}
              onNavigate={(worldX, worldY) =>
                editorApiRef.current?.navigateTo(worldX, worldY)
              }
            />
            {selectionTiles && selectionTiles.length > 0 && (
              <SelectionPanel
                tileCount={selectionTiles.length}
                entityLayer={activeLayer === "entity"}
                onFill={handleSelectionFill}
                onClear={handleSelectionClear}
                onCancel={handleSelectionCancel}
              />
            )}
          </div>
            {/* M14-T2: 热力图/移速切换按钮 */}
            <div className="absolute left-3 bottom-3 z-10 flex flex-col gap-1">
              <button
                type="button"
                className={"rounded border px-2 py-1 text-xs " + (heatmapVisible ? "border-sky-500 bg-sky-600/30 text-sky-200" : "border-zinc-600 bg-zinc-900/95 text-zinc-300 hover:bg-zinc-800")}
                onClick={() => setHeatmapVisible((v) => !v)}
              >
                {"热力图:" + (heatmapVisible ? "开" : "关")}
              </button>
              <button
                type="button"
                className={"rounded border px-2 py-1 text-xs " + (moveCostVisible ? "border-sky-500 bg-sky-600/30 text-sky-200" : "border-zinc-600 bg-zinc-900/95 text-zinc-300 hover:bg-zinc-800")}
                onClick={() => setMoveCostVisible((v) => !v)}
              >
                {"移速层:" + (moveCostVisible ? "开" : "关")}
              </button>
            </div>
            <ResourceHeatmapLegend visible={heatmapVisible} />
            {/* M8: 胜利条件面板 */}
            <div className="absolute left-3 top-3 z-10 flex flex-col gap-1">
              <button
                type="button"
                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
                onClick={() => setVictoryPanelOpen((v) => !v)}
              >
                {victoryPanelOpen ? "关闭胜利面板" : "胜利条件"}
              </button>
              {victoryPanelOpen && (
                <div className="max-h-[70vh] w-80 overflow-y-auto">
                  <VictoryPanel mapDir={mapDir} />
                </div>
              )}
            </div>
            {/* M11: 事件编辑器面板 */}
            <div className="absolute left-3 top-16 z-10 flex flex-col gap-1">
              <button
                type="button"
                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
                onClick={() => setEventEditorOpen((v) => !v)}
              >
                {eventEditorOpen ? "关闭事件编辑" : "事件编辑"}
              </button>
              {eventEditorOpen && (
                <div className="max-h-[70vh] w-80 overflow-y-auto">
                  <EventEditor mapDir={mapDir} />
                </div>
              )}
            </div>
            {/* M13: 地图工坊面板 */}
            <div className="absolute left-3 top-28 z-10 flex flex-col gap-1">
              <button
                type="button"
                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
                onClick={() => setWorkshopOpen((v) => !v)}
              >
                {workshopOpen ? "关闭工坊" : "地图工坊"}
              </button>
              {workshopOpen && (
                <div className="max-h-[70vh] w-80 overflow-y-auto">
                  <WorkshopPanel />
                </div>
              )}
            </div>
            {/* M14-T0: 高度笔刷面板 */}
            {toolMode === "height" && (
              <div className="absolute right-3 bottom-[178px] z-10 w-64">
                <HeightBrushPanel config={heightBrushConfig} onChange={setHeightBrushConfig} />
              </div>
            )}
            {/* M14-T1: 资源喷涂面板 */}
            {toolMode === "spray" && (
              <div className="absolute right-3 bottom-[178px] z-10 w-64">
                <ResourceSprayPanel config={sprayConfig} onChange={setSprayConfig} />
              </div>
            )}
            {/* M14-T1: 批量操作对话框 */}
            {batchDialogOpen && selectionTiles && selectionTiles.length > 0 && (
              <BatchLevelDialog
                tileCount={selectionTiles.length}
                onConfirm={handleBatchConfirm}
                onCancel={() => setBatchDialogOpen(false)}
              />
            )}

          <StatusBar status={viewportStatus} tileInfo={tileInfo} />
        </>
      ) : (
        <main className="flex flex-1 items-center justify-center">
          <p className="text-sm text-zinc-500">输入 map.pkg 目录后点击加载</p>
        </main>
      )}
      {error && (
        <footer className="border-t border-zinc-700 px-4 py-2 text-sm text-red-400">
          {error}
        </footer>
      )}
    </div>
  );
}
