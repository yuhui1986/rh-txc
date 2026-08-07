// 区划画笔选择器(M2 §6.4):region_id 列表 + 颜色预览 + 新建区划 + 画笔大小。

import { regionColor } from "../utils/layerColors";

interface RegionPickerProps {
  /** 已知区划 ID 列表(不含 0;0 = 无区划,固定提供)。 */
  regionIds: number[];
  /** 当前选中的 region_id。 */
  selected: number;
  /** 画笔尺寸(1/3/5)。 */
  brushSize: number;
  onSelect: (id: number) => void;
  /** 新建区划(max+1)并选中。 */
  onAddRegion: () => void;
  onBrushSize: (size: number) => void;
}

function Swatch({ id }: { id: number }) {
  const swatch = regionColor(id);
  return (
    <span
      className="inline-block h-4 w-4 rounded-sm border border-zinc-600"
      style={{
        backgroundColor: swatch
          ? `#${swatch.color.toString(16).padStart(6, "0")}`
          : "transparent",
      }}
    />
  );
}

export function RegionPicker({
  regionIds,
  selected,
  brushSize,
  onSelect,
  onAddRegion,
  onBrushSize,
}: RegionPickerProps) {
  const itemClass = (active: boolean) =>
    `flex items-center gap-1.5 rounded border px-2 py-0.5 text-xs ${
      active
        ? "border-sky-400 bg-sky-900/60 text-sky-100"
        : "border-zinc-600 text-zinc-300 hover:border-zinc-400"
    }`;
  return (
    <div className="flex items-center gap-3 text-xs text-zinc-400">
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          title="无区划(ID=0,擦除)"
          aria-pressed={selected === 0}
          className={itemClass(selected === 0)}
          onClick={() => onSelect(0)}
        >
          <Swatch id={0} />
          <span>无</span>
        </button>
        {regionIds.map((id) => (
          <button
            key={id}
            type="button"
            title={`区划 ${id}`}
            aria-pressed={selected === id}
            className={itemClass(selected === id)}
            onClick={() => onSelect(id)}
          >
            <Swatch id={id} />
            <span>{id}</span>
          </button>
        ))}
        <button
          type="button"
          title="新建区划(ID = 当前最大 + 1)"
          className="rounded border border-dashed border-zinc-600 px-2 py-0.5 text-zinc-300 hover:border-zinc-400"
          onClick={onAddRegion}
        >
          + 新建
        </button>
      </div>
      <span className="h-5 w-px bg-zinc-700" />
      <div className="flex items-center gap-1.5">
        <span>画笔</span>
        {[1, 3, 5].map((size) => (
          <button
            key={size}
            type="button"
            title={`${size}×${size} 画笔`}
            aria-pressed={brushSize === size}
            className={`rounded border px-2 py-0.5 ${
              brushSize === size
                ? "border-sky-400 bg-sky-900/60 text-sky-100"
                : "border-zinc-600 text-zinc-300 hover:border-zinc-400"
            }`}
            onClick={() => onBrushSize(size)}
          >
            {size}×{size}
          </button>
        ))}
      </div>
    </div>
  );
}