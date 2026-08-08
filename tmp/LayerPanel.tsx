// 图层面板(M2 §4.4):图层列表、可见性切换、活跃层选择、透明度滑块。

import type { LayerKind, LayerState } from "../document/LayerManager";

const LAYER_LABELS: Record<LayerKind, string> = {
  terrain: "地形",
  feature: "特征",
  resource: "资源",
  region: "区划",
  entity: "实体",
  passability: "通行",
  elevation: "高程",
};

interface LayerPanelProps {
  layers: LayerState[];
  onToggleVisibility: (kind: LayerKind) => void;
  onSetActive: (kind: LayerKind) => void;
  onOpacityChange: (kind: LayerKind, opacity: number) => void;
}

export function LayerPanel({
  layers,
  onToggleVisibility,
  onSetActive,
  onOpacityChange,
}: LayerPanelProps) {
  const active = layers.find((l) => l.active) ?? layers[0];
  return (
    <aside className="flex w-56 flex-col border-r border-zinc-700 bg-zinc-900">
      <div className="border-b border-zinc-700 px-3 py-2 text-sm font-semibold">
        图层
      </div>
      <ul className="flex-1 overflow-y-auto py-1">
        {layers.map((layer) => (
          <li key={layer.kind}>
            <div
              className={`flex items-center gap-2 px-3 py-1.5 text-sm ${
                layer.active
                  ? "bg-sky-900/60 text-sky-100"
                  : "text-zinc-300 hover:bg-zinc-800"
              }`}
            >
              {layer.active ? "▶" : <span className="w-3" />}
              <button
                type="button"
                className="flex-1 text-left"
                title={`设为活跃图层(${layer.kind})`}
                onClick={() => onSetActive(layer.kind)}
              >
                {LAYER_LABELS[layer.kind]}({layer.kind})
              </button>
              <button
                type="button"
                className="rounded px-1 hover:bg-zinc-700"
                title={layer.visible ? "隐藏图层" : "显示图层"}
                aria-pressed={layer.visible}
                onClick={() => onToggleVisibility(layer.kind)}
              >
                {layer.visible ? "👁" : "─"}
              </button>
            </div>
          </li>
        ))}
      </ul>
      {active && (
        <div className="border-t border-zinc-700 px-3 py-2">
          <label className="flex items-center gap-2 text-xs text-zinc-400">
            透明度
            <input
              type="range"
              min={0}
              max={100}
              value={Math.round(active.opacity * 100)}
              className="flex-1"
              onChange={(e) =>
                onOpacityChange(active.kind, Number(e.target.value) / 100)
              }
            />
            <span className="w-9 text-right">
              {Math.round(active.opacity * 100)}%
            </span>
          </label>
        </div>
      )}
    </aside>
  );
}
