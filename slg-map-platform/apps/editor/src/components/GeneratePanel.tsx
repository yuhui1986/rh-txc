// M3-T5:生成面板 —— 参数输入 + 生成按钮,经 Tauri IPC 调 Rust generate_map。

import { useCallback, useState } from "react";
import { generateMap } from "../ipc/commands";
import type { GenerateParamsWire, GenerateSummaryWire } from "../ipc/types";
import { useMouseLeaveClose } from "../utils/useMouseLeaveClose";

interface GeneratePanelProps {
  /** 生成成功回调(参数为输出目录,可作为新加载路径)。 */
  onGenerated?: (outputDir: string) => void;
}

const DEFAULT_VALUES = {
  seed: 24301,
  width: 2048,
  height: 1536,
  sea_level: 0.35,
  mountain_level: 0.7,
  forest_density: 0.3,
  river_count: 3,
  region_count: 8,
  city_count: 5,
};

type NumericKey = keyof typeof DEFAULT_VALUES;

const FIELDS: { key: NumericKey; label: string; step?: number }[] = [
  { key: "seed", label: "seed" },
  { key: "width", label: "宽(tiles)" },
  { key: "height", label: "高(tiles)" },
  { key: "sea_level", label: "sea_level", step: 0.01 },
  { key: "mountain_level", label: "mountain", step: 0.01 },
  { key: "forest_density", label: "forest", step: 0.01 },
  { key: "river_count", label: "河流数" },
  { key: "region_count", label: "区划数" },
  { key: "city_count", label: "NPC 城数" },
];

export function GeneratePanel({ onGenerated }: GeneratePanelProps) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [summary, setSummary] = useState<GenerateSummaryWire | null>(null);
  const [outputDir, setOutputDir] = useState("../../target/gen-map.pkg");
  // M3-T5 交互修复:鼠标移出弹窗自动关闭(见 utils/useMouseLeaveClose)。
  const closePanel = useCallback(() => setOpen(false), []);
  const popoverRef = useMouseLeaveClose(open, closePanel);
  const [values, setValues] = useState(DEFAULT_VALUES);

  const handleGenerate = async () => {
    const keys = Object.keys(DEFAULT_VALUES) as NumericKey[];
    if (keys.some((key) => !Number.isFinite(values[key]))) {
      setError("参数必须全部为数字");
      return;
    }
    setBusy(true);
    setError("");
    setSummary(null);
    try {
      const params: GenerateParamsWire = { ...values, output_dir: outputDir };
      const result = await generateMap(params);
      setSummary(result);
      onGenerated?.(result.output_dir);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative">
      <button
        type="button"
        className="rounded border border-zinc-600 px-3 py-1 text-sm hover:bg-zinc-700"
        onClick={() => setOpen((v) => !v)}
      >
        生成地图
      </button>
      {open && (
        <div ref={popoverRef} className="absolute left-0 top-full z-30 mt-1 w-96 rounded border border-zinc-700 bg-zinc-900 p-3 shadow-xl">
          <div className="grid grid-cols-3 gap-2">
            {FIELDS.map((field) => (
              <label
                key={field.key}
                className="flex flex-col gap-0.5 text-xs text-zinc-400"
              >
                {field.label}
                <input
                  type="number"
                  step={field.step ?? 1}
                  value={
                    Number.isFinite(values[field.key]) ? values[field.key] : ""
                  }
                  onChange={(e) =>
                    setValues((v) => ({
                      ...v,
                      [field.key]: e.target.valueAsNumber,
                    }))
                  }
                  className="rounded border border-zinc-600 bg-zinc-800 px-1.5 py-0.5 text-sm text-zinc-100"
                />
              </label>
            ))}
          </div>
          <label className="mt-2 flex flex-col gap-0.5 text-xs text-zinc-400">
            输出目录(map.pkg)
            <input
              value={outputDir}
              onChange={(e) => setOutputDir(e.target.value)}
              className="rounded border border-zinc-600 bg-zinc-800 px-1.5 py-0.5 text-sm text-zinc-100"
            />
          </label>
          <div className="mt-3 flex items-center gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={handleGenerate}
              className="rounded bg-emerald-700 px-3 py-1 text-sm hover:bg-emerald-600 disabled:opacity-50"
            >
              {busy ? "生成中…" : "生成"}
            </button>
            {busy && (
              <span className="text-xs text-zinc-400">
                全图生成约需十余秒,请稍候
              </span>
            )}
          </div>
          {summary && (
            <p className="mt-2 break-all text-xs text-emerald-400">
              已生成 {summary.chunk_count} chunks / {summary.entity_count}{" "}
              实体 / {summary.region_count} 区划 → {summary.output_dir}
            </p>
          )}
          {error && <p className="mt-2 break-all text-xs text-red-400">{error}</p>}
        </div>
      )}
    </div>
  );
}