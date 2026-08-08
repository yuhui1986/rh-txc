// 工具栏（M1 §10-T4:网格切换;M2-T1:撤销/重做;M2-T2:选择工具模式）。

import { ENTITY_REGISTRY } from "../document/EntityRegistry";
import type { ToolMode } from "./EditorCanvas";

interface ToolbarProps {
  gridVisible: boolean;
  onToggleGrid: () => void;
  /** M2-T1:命令栈历史状态（驱动按钮可用性）。 */
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  /** M2-T2:选择工具模式。 */
  toolMode: ToolMode;
  onToolModeChange: (mode: ToolMode) => void;
  /** M2-T3:实体放置。 */
  entityTypeKey: string;
  onEntityTypeKeyChange: (key: string) => void;
}

export function Toolbar({
  gridVisible,
  onToggleGrid,
  canUndo,
  canRedo,
  onUndo,
  onRedo,
  toolMode,
  onToolModeChange,
  entityTypeKey,
  onEntityTypeKeyChange,
}: ToolbarProps) {
  const modeBtn = (mode: ToolMode, label: string, title: string) => (
    <button
      type="button"
      aria-pressed={toolMode === mode}
      title={title}
      className={`rounded border px-3 py-1 text-sm ${
        toolMode === mode
          ? "border-sky-500 bg-sky-600/30 text-sky-200"
          : "border-zinc-600 bg-zinc-800 text-zinc-300 hover:bg-zinc-700"
      }`}
      onClick={() => onToolModeChange(mode)}
    >
      {label}
    </button>
  );
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        title="撤销 (Ctrl+Z)"
        disabled={!canUndo}
        className="rounded border border-zinc-600 bg-zinc-800 px-3 py-1 text-sm text-zinc-300 hover:bg-zinc-700 disabled:cursor-not-allowed disabled:opacity-40"
        onClick={onUndo}
      >
        撤销
      </button>
      <button
        type="button"
        title="重做 (Ctrl+Y / Ctrl+Shift+Z)"
        disabled={!canRedo}
        className="rounded border border-zinc-600 bg-zinc-800 px-3 py-1 text-sm text-zinc-300 hover:bg-zinc-700 disabled:cursor-not-allowed disabled:opacity-40"
        onClick={onRedo}
      >
        重做
      </button>
      <span className="mx-1 h-5 w-px bg-zinc-700" />
      {modeBtn("rect", "矩形选择", "拖拽框选;Shift+拖拽追加选区")}
      {modeBtn("wand", "魔棒", "点击选择同值连通区域")}
      {modeBtn("select", "点选", "点击选中实体;点击空地显示 tile 值;Delete 删除选中实体;快捷键 V")}
      {modeBtn("entity", "实体", "点击地图放置所选实体;点击已有实体则选中")}
      {modeBtn("region", "区划", "点击/拖拽涂刷当前区划 ID")}
  {modeBtn("height", "高度笔刷", "点击/拖拽编辑地形高度(elevation)")}
  {modeBtn("spray", "资源喷涂", "点击/拖拽喷涂资源类型和等级")}
      <span className="mx-1 h-5 w-px bg-zinc-700" />
      {toolMode === "entity" && (
        <select
          value={entityTypeKey}
          title="选择要放置的实体类型"
          className="rounded border border-zinc-600 bg-zinc-800 px-2 py-1 text-sm text-zinc-300"
          onChange={(e) => onEntityTypeKeyChange(e.target.value)}
        >
          {Object.values(ENTITY_REGISTRY).map((def) => (
            <option key={def.key} value={def.key}>
              {def.label} {def.footprint.w}×{def.footprint.h}
            </option>
          ))}
        </select>
      )}
      <span className="mx-1 h-5 w-px bg-zinc-700" />
      <button
        type="button"
        aria-pressed={gridVisible}
        title="显示/隐藏网格线"
        className={`rounded border px-3 py-1 text-sm ${
          gridVisible
            ? "border-sky-500 bg-sky-600/30 text-sky-200"
            : "border-zinc-600 bg-zinc-800 text-zinc-300 hover:bg-zinc-700"
        }`}
        onClick={onToggleGrid}
      >
        网格:{gridVisible ? "开" : "关"}
      </button>
    </div>
  );
}