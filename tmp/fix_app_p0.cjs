const fs = require('fs');
const path = 'D:/AI/apps/workspace/rh-txc/rh-txc/slg-map-platform/apps/editor/src/App.tsx';
let lines = fs.readFileSync(path, 'utf8').split('\n');

// === FIX 1: Add missing props to EditorCanvas (around line 391-409) ===
// Find the line with "onTileInspect={setTileInfo}" and add the missing props after it
for (let i = 0; i < lines.length; i++) {
  if (lines[i].includes('onTileInspect={setTileInfo}')) {
    // Add missing M14 props before the closing />
    lines[i] = lines[i].replace(
      'onTileInspect={setTileInfo}',
      'onTileInspect={setTileInfo}\n' +
      '              heightBrushConfig={heightBrushConfig}\n' +
      '              sprayConfig={sprayConfig}\n' +
      '              heatmapVisible={heatmapVisible}\n' +
      '              moveCostVisible={moveCostVisible}'
    );
    break;
  }
}

// === FIX 2: Mount missing components in JSX ===
// Find the closing </> of the doc section (before StatusBar)
// Insert VictoryPanel, EventEditor, WorkshopPanel, HeightBrushPanel, ResourceSprayPanel, BatchLevelDialog
for (let i = 0; i < lines.length; i++) {
  if (lines[i].includes('<StatusBar status={viewportStatus}')) {
    // Insert before StatusBar
    const insertLines = [
      '            {/* M8: 胜利条件面板 */}',
      '            <div className="absolute left-3 top-3 z-10 flex flex-col gap-1">',
      '              <button',
      '                type="button"',
      '                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"',
      '                onClick={() => setVictoryPanelOpen((v) => !v)}',
      '              >',
      '                {victoryPanelOpen ? "关闭胜利面板" : "胜利条件"}',
      '              </button>',
      '              {victoryPanelOpen && (',
      '                <div className="max-h-[70vh] w-80 overflow-y-auto">',
      '                  <VictoryPanel mapDir={mapDir} />',
      '                </div>',
      '              )}',
      '            </div>',
      '            {/* M11: 事件编辑器面板 */}',
      '            <div className="absolute left-3 top-16 z-10 flex flex-col gap-1">',
      '              <button',
      '                type="button"',
      '                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"',
      '                onClick={() => setEventEditorOpen((v) => !v)}',
      '              >',
      '                {eventEditorOpen ? "关闭事件编辑" : "事件编辑"}',
      '              </button>',
      '              {eventEditorOpen && (',
      '                <div className="max-h-[70vh] w-80 overflow-y-auto">',
      '                  <EventEditor mapDir={mapDir} />',
      '                </div>',
      '              )}',
      '            </div>',
      '            {/* M13: 地图工坊面板 */}',
      '            <div className="absolute left-3 top-28 z-10 flex flex-col gap-1">',
      '              <button',
      '                type="button"',
      '                className="rounded border border-zinc-600 bg-zinc-900/95 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-800"',
      '                onClick={() => setWorkshopOpen((v) => !v)}',
      '              >',
      '                {workshopOpen ? "关闭工坊" : "地图工坊"}',
      '              </button>',
      '              {workshopOpen && (',
      '                <div className="max-h-[70vh] w-80 overflow-y-auto">',
      '                  <WorkshopPanel mapDir={mapDir} />',
      '                </div>',
      '              )}',
      '            </div>',
      '            {/* M14-T0: 高度笔刷面板 */}',
      '            {toolMode === "height" && (',
      '              <div className="absolute right-3 bottom-[178px] z-10 w-64">',
      '                <HeightBrushPanel config={heightBrushConfig} onChange={setHeightBrushConfig} />',
      '              </div>',
      '            )}',
      '            {/* M14-T1: 资源喷涂面板 */}',
      '            {toolMode === "spray" && (',
      '              <div className="absolute right-3 bottom-[178px] z-10 w-64">',
      '                <ResourceSprayPanel config={sprayConfig} onChange={setSprayConfig} />',
      '              </div>',
      '            )}',
      '            {/* M14-T1: 批量操作对话框 */}',
      '            {batchDialogOpen && selectionTiles && selectionTiles.length > 0 && (',
      '              <BatchLevelDialog',
      '                tileCount={selectionTiles.length}',
      '                onConfirm={handleBatchConfirm}',
      '                onCancel={() => setBatchDialogOpen(false)}',
      '              />',
      '            )}',
      '',
    ];
    lines.splice(i, 0, ...insertLines);
    break;
  }
}

fs.writeFileSync(path, lines.join('\n'), 'utf8');
console.log('App.tsx fixed: added missing props and mounted components');
