// 状态栏(M1 §10-T3):悬停 tile 坐标、缩放比、可见 chunk 数;M2-T6:tile 值。

import type { ViewportStatus } from "../canvas/ViewportController";

export function StatusBar({
  status,
  tileInfo,
}: {
  status: ViewportStatus | null;
  /** M2-T6:点选模式显示活跃层 tile 值。 */
  tileInfo?: string | null;
}) {
  const hover = status?.hoverTile;
  return (
    <footer className="flex h-7 shrink-0 items-center gap-6 border-t border-zinc-700 bg-zinc-900 px-4 text-xs text-zinc-400">
      <span className="min-w-28">
        {hover ? `Tile (${hover.x}, ${hover.y})` : "Tile —"}
      </span>
      <span>缩放 {status ? `${Math.round(status.zoom * 100)}%` : "—"}</span>
      <span>可见 chunk {status?.visibleChunkCount ?? "—"}</span>
      {tileInfo && <span className="text-zinc-300">{tileInfo}</span>}
    </footer>
  );
}
