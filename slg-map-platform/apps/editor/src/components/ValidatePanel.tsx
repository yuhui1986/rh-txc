// M3-T5:校验面板 —— 执行校验并以报告列表展示,支持定位问题 tile。

import { useCallback, useState } from "react";
import { validateMap } from "../ipc/commands";
import type { ValidateReportWire, ValidationIssueWire } from "../ipc/types";
import { useMouseLeaveClose } from "../utils/useMouseLeaveClose";

interface ValidatePanelProps {
  /** 待校验的 map.pkg 目录(当前加载路径)。 */
  mapDir: string;
  /** 定位回调(跳转到问题首个 tile)。 */
  onLocate?: (x: number, y: number) => void;
}

function IssueRow({
  issue,
  onLocate,
}: {
  issue: ValidationIssueWire;
  onLocate?: (x: number, y: number) => void;
}) {
  const isError = issue.severity === "error";
  const firstTile = issue.tiles.length > 0 ? issue.tiles[0] : null;
  return (
    <li className="flex items-start gap-2 border-b border-zinc-800 py-1 text-xs last:border-b-0">
      <span className={isError ? "text-red-400" : "text-yellow-400"}>
        [{issue.category}]
      </span>
      <span className="flex-1 break-all text-zinc-200">{issue.message}</span>
      {firstTile && onLocate && (
        <button
          type="button"
          className="shrink-0 rounded border border-zinc-600 px-1.5 hover:bg-zinc-700"
          onClick={() => onLocate(firstTile[0], firstTile[1])}
          title={`定位到 (${firstTile[0]}, ${firstTile[1]}),共 ${issue.tiles.length} 个 tile`}
        >
          定位
        </button>
      )}
    </li>
  );
}

export function ValidatePanel({ mapDir, onLocate }: ValidatePanelProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [report, setReport] = useState<ValidateReportWire | null>(null);
  const [open, setOpen] = useState(false);
  // M3-T5 交互修复:鼠标移出报告弹窗自动关闭;刚弹出尚未移入过则保持展示。
  const closePanel = useCallback(() => setOpen(false), []);
  const popoverRef = useMouseLeaveClose(open, closePanel);

  const handleValidate = async () => {
    setBusy(true);
    setError("");
    try {
      const result = await validateMap(mapDir);
      setReport(result);
      setOpen(true);
    } catch (e) {
      setError(String(e));
      setReport(null);
      setOpen(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative">
      <button
        type="button"
        disabled={busy || !mapDir}
        onClick={handleValidate}
        className="rounded border border-zinc-600 px-3 py-1 text-sm hover:bg-zinc-700 disabled:opacity-50"
      >
        {busy ? "校验中…" : "校验地图"}
      </button>
      {open && (
        <div ref={popoverRef} className="absolute left-0 top-full z-30 mt-1 max-h-96 w-[36rem] overflow-y-auto rounded border border-zinc-700 bg-zinc-900 p-3 text-sm shadow-xl">
          <div className="flex items-center justify-between gap-2">
            {report ? (
              <span
                className={
                  report.passed
                    ? "font-semibold text-emerald-400"
                    : "font-semibold text-red-400"
                }
              >
                {report.passed ? "PASSED" : "FAILED"}
              </span>
            ) : (
              <span className="font-semibold text-red-400">校验未完成</span>
            )}
            {report && (
              <span className="text-xs text-zinc-400">
                tiles {report.stats.total_tiles} / 可通行{" "}
                {(report.stats.passable_ratio * 100).toFixed(1)}% / 区划{" "}
                {report.stats.region_count} / 实体 {report.stats.entity_count}{" "}
                / 错误 {report.errors.length} / 警告{" "}
                {report.warnings.length}
              </span>
            )}
            <button
              type="button"
              className="rounded px-1.5 hover:bg-zinc-700"
              onClick={() => setOpen(false)}
            >
              ×
            </button>
          </div>
          {error && <p className="mt-2 break-all text-xs text-red-400">{error}</p>}
          {report && report.errors.length > 0 && (
            <>
              <h4 className="mt-2 text-xs font-semibold text-red-400">错误</h4>
              <ul>
                {report.errors.map((issue, i) => (
                  <IssueRow key={`e${i}`} issue={issue} onLocate={onLocate} />
                ))}
              </ul>
            </>
          )}
          {report && report.warnings.length > 0 && (
            <>
              <h4 className="mt-2 text-xs font-semibold text-yellow-400">
                警告
              </h4>
              <ul>
                {report.warnings.map((issue, i) => (
                  <IssueRow key={`w${i}`} issue={issue} onLocate={onLocate} />
                ))}
              </ul>
            </>
          )}
          {report &&
            report.errors.length === 0 &&
            report.warnings.length === 0 && (
              <p className="mt-2 text-xs text-zinc-400">无任何问题报告。</p>
            )}
        </div>
      )}
    </div>
  );
}