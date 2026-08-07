// 填充值选择器(M2 T0b):按活跃图层提供对应的填充值 UI。

import { FEATURE_NAMES, RESOURCE_NAMES, regionColor } from "../utils/layerColors";
import { TerrainPicker } from "./TerrainPicker";
import type { FillableLayer } from "../document/FillCommand";

interface FillValuePickerProps {
  layer: FillableLayer;
  terrainValue: number;
  featureValue: number;
  resourceValue: number;
  regionValue: number;
  passabilityValue: number;
  onTerrain: (v: number) => void;
  onFeature: (v: number) => void;
  onResource: (v: number) => void;
  onRegion: (v: number) => void;
  onPassability: (v: number) => void;
}

/** 通用小号按钮组(feature/resource/passability)。 */
function ValueButtons({
  names,
  selected,
  onSelect,
}: {
  names: string[];
  selected: number;
  onSelect: (v: number) => void;
}) {
  return (
    <div className="flex items-center gap-1.5">
      {names.map((name, value) => (
        <button
          key={name}
          type="button"
          title={`${name} (${value})`}
          aria-pressed={selected === value}
          className={`rounded border px-2 py-0.5 text-xs ${
            selected === value
              ? "border-sky-400 bg-sky-900/60 text-sky-100"
              : "border-zinc-600 text-zinc-300 hover:border-zinc-400"
          }`}
          onClick={() => onSelect(value)}
        >
          {name}
        </button>
      ))}
    </div>
  );
}

export function FillValuePicker(props: FillValuePickerProps) {
  switch (props.layer) {
    case "terrain":
      return (
        <TerrainPicker selected={props.terrainValue} onSelect={props.onTerrain} />
      );
    case "feature":
      return (
        <ValueButtons
          names={FEATURE_NAMES}
          selected={props.featureValue}
          onSelect={props.onFeature}
        />
      );
    case "resource":
      return (
        <ValueButtons
          names={RESOURCE_NAMES}
          selected={props.resourceValue}
          onSelect={props.onResource}
        />
      );
    case "region": {
      const swatch = regionColor(props.regionValue);
      return (
        <div className="flex items-center gap-2 text-xs text-zinc-400">
          <span>区划 ID</span>
          <input
            type="number"
            min={0}
            max={65535}
            value={props.regionValue}
            className="w-20 rounded border border-zinc-600 bg-zinc-800 px-1.5 py-0.5 text-sm text-zinc-100"
            onChange={(e) => {
              const v = Number(e.target.value);
              if (Number.isInteger(v) && v >= 0 && v <= 65535) {
                props.onRegion(v);
              }
            }}
          />
          <span
            className="inline-block h-4 w-4 rounded-sm border border-zinc-600"
            style={{
              backgroundColor: swatch
                ? `#${swatch.color.toString(16).padStart(6, "0")}`
                : "transparent",
            }}
            title="区划颜色(ID 哈希)"
          />
        </div>
      );
    }
    case "passability":
      return (
        <ValueButtons
          names={["通行", "阻挡"]}
          selected={props.passabilityValue}
          onSelect={props.onPassability}
        />
      );
  }
}
