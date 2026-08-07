// 地形选择面板(M1 §10-T4):8 种地形颜色按钮,选择当前绘制地形。

import { TERRAIN_COLORS, TERRAIN_NAMES } from "../utils/terrainColors";

const TERRAIN_IDS = [0, 1, 2, 3, 4, 5, 6, 7];

interface TerrainPickerProps {
  selected: number;
  onSelect: (terrain: number) => void;
}

function colorCss(color: number): string {
  return `#${color.toString(16).padStart(6, "0")}`;
}

export function TerrainPicker({ selected, onSelect }: TerrainPickerProps) {
  return (
    <div className="flex items-center gap-1.5">
      <span className="text-xs text-zinc-500">地形</span>
      {TERRAIN_IDS.map((id) => (
        <button
          key={id}
          type="button"
          title={`${TERRAIN_NAMES[id]} (${id})`}
          aria-pressed={selected === id}
          className={`h-6 w-6 rounded-sm border ${
            selected === id
              ? "border-white ring-2 ring-sky-400"
              : "border-zinc-600 hover:border-zinc-400"
          }`}
          style={{ backgroundColor: colorCss(TERRAIN_COLORS[id]) }}
          onClick={() => onSelect(id)}
        />
      ))}
    </div>
  );
}
