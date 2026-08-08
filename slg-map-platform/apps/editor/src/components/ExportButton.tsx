// M3-T5:导出按钮 —— 将 map.pkg 导出为 runtime 目录,带进度与结果展示。

import { useCallback, useState } from "react";
import { exportMap } from "../ipc/commands";
import type { ExportSummaryWire } from "../ipc/types";
import { useMouseLeaveClose } from "../utils/useMouseLeaveClose";

interface ExportButtonProps {
  /** 输入 map.pkg 目录(当前加载路径)。 */
  inputDir: string;
}

export function ExportButton({ inputDir }: ExportButtonProps) {
  const [open, setOpen] = useState(false);
  const [outputDir, setOutputDir] = useState("../../target/runtime");
  const [overwrite, setOverwrite] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [summary, setSummary] = useState<ExportSummaryWire | null>(null);
  // M3-T5 交互修复:鼠标移出弹窗自动关闭(见 utils/useMouseLeaveClose)。
  const closePanel = useCallback(() => setOpen(false), []);
  const popoverRef = useMouseLeaveClose(open, closePanel);

  const handleExport = async () => {
    setBusy(true);
    setError("");
    setSummary(null);
    try {
      const result = await exportMap(inputDir, outputDir, overwrite);
      setSummary(result);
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
        disabled={busy || !inputDir}
        onClick={() => setOpen((v) => !v)}
        className="rounded border border-zinc-600 px-3 py-1 text-sm hover:bg-zinc-700 disabled:opacity-50"
      >
        导出 runtime
      </button>
      {open && (
        <div ref={popoverRef} className="absolute left-0 top-full z-30 mt-1 w-96 rounded border border-zinc-700 bg-zinc-900 p-3 text-sm shadow-xl">
          <p className="break-all text-xs text-zinc-400">
            输入:{inputDir || "(未设置 map.pkg 路径)"}
          </p>
          <label className="mt-2 flex flex-col gap-0.5 text-xs text-zinc-400">
            输出目录(runtime)
            <input
              value={outputDir}
              onChange={(e) => setOutputDir(e.target.value)}
              className="rounded border border-zinc-600 bg-zinc-800 px-1.5 py-0.5 text-sm text-zinc-100"
            />
          </label>
          <label className="mt-2 flex items-center gap-1.5 text-xs text-zinc-400">
            <input
              type="checkbox"
              checked={overwrite}
              onChange={(e) => setOverwrite(e.target.checked)}
            />
            覆盖已存在的输出目录
          </label>
          <div className="mt-3 flex items-center gap-2">
            <button
              type="button"
              disabled={busy || !inputDir || !outputDir}
              onClick={handleExport}
              className="rounded bg-sky-700 px-3 py-1 text-sm hover:bg-sky-600 disabled:opacity-50"
            >
              {busy ? "导出中…" : "导出"}
            </button>
            {busy && (
              <span className="text-xs text-zinc-400">
                校验 + 重编码 768 chunks,请稍候
              </span>
            )}
          </div>
          {summary && (
            <div className="mt-2 text-xs text-emerald-400">
              <p>已导出 {summary.chunk_count} chunks:</p>
              <p className="break-all text-zinc-400">{summary.manifest_path}</p>
              <p className="break-all text-zinc-400">{summary.factions_path}</p>
              <p className="break-all text-zinc-400">{summary.minimap_path}</p>
              {summary.warnings.map((warning, i) => (
                <p key={i} className="text-yellow-400">
                  [WARN] {warning}
                </p>
              ))}
            </div>
          )}
          {error && <p className="mt-2 break-all text-xs text-red-400">{error}</p>}
        </div>
      )}
    </div>
  );
}