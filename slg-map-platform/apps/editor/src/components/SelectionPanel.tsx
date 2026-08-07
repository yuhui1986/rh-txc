// M2-T2: 选区操作面板（设计文档 §7.3）。

interface SelectionPanelProps {
  tileCount: number;
  /** 活跃层为 entity 时填充/清除不可用（实体操作见 T6）。 */
  entityLayer: boolean;
  onFill: () => void;
  onClear: () => void;
  onCancel: () => void;
}

const btnClass =
  "rounded border border-zinc-600 bg-zinc-800 px-2 py-1 text-xs text-zinc-200 hover:bg-zinc-700 disabled:cursor-not-allowed disabled:opacity-40";

export function SelectionPanel({
  tileCount,
  entityLayer,
  onFill,
  onClear,
  onCancel,
}: SelectionPanelProps) {
  return (
    <div className="absolute right-3 top-3 z-10 w-56 rounded border border-zinc-600 bg-zinc-900/95 p-3 text-sm shadow-lg">
      <div className="mb-1 font-semibold text-zinc-100">选区操作</div>
      <div className="mb-2 text-xs text-zinc-400">已选: {tileCount} tiles</div>
      <div className="flex flex-wrap gap-1.5">
        <button
          type="button"
          className={btnClass}
          disabled={entityLayer}
          title={entityLayer ? "实体层无填充（见 M2-T6）" : "以当前填充值填充选区"}
          onClick={onFill}
        >
          填充
        </button>
        <button
          type="button"
          className={btnClass}
          disabled={entityLayer}
          title="将选区内活跃图层重置为默认值 0"
          onClick={onClear}
        >
          清除
        </button>
        <button
          type="button"
          className={btnClass}
          disabled
          title="实体删除见 M2-T6"
        >
          删除实体
        </button>
        <button
          type="button"
          className={btnClass}
          title="取消选区（Esc）"
          onClick={onCancel}
        >
          取消选区
        </button>
      </div>
    </div>
  );
}