// 小地图(M2 §8.4):右下角全图概览 + 视口指示器 + 点击/拖拽导航。
// 地形纹理缓存,数据变更后节流重绘(≤1 次/秒,禁令 7)。

import { useEffect, useRef } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import {
  MINIMAP_HEIGHT,
  MINIMAP_WIDTH,
  renderMinimap,
} from "../canvas/MinimapRenderer";
import type { MinimapImageData } from "../canvas/MinimapRenderer";
import type { ViewportStatus } from "../canvas/ViewportController";
import type { MapDocument } from "../document/MapDocument";
import { TILE_PX } from "../utils/constants";

interface MinimapProps {
  doc: MapDocument;
  /** 视口状态(worldX/Y/Width/Height 为世界 px)。 */
  viewport: ViewportStatus | null;
  /** 数据版本号(每次命令后递增),触发节流重绘。 */
  dataVersion: number;
  onNavigate: (worldX: number, worldY: number) => void;
}

const REFRESH_INTERVAL_MS = 1000;

export function Minimap({
  doc,
  viewport,
  dataVersion,
  onNavigate,
}: MinimapProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const terrainRef = useRef<MinimapImageData | null>(null);
  const lastRenderRef = useRef(0);
  const timerRef = useRef(0);
  const draggingRef = useRef(false);

  // 重建地形底图(离屏 stub 表面 → 字节缓存)。
  const rebuildTerrain = () => {
    let captured: MinimapImageData | null = null;
    renderMinimap(doc, (w, h) => ({
      width: w,
      height: h,
      getContext: () => ({
        createImageData: (iw, ih) => ({
          width: iw,
          height: ih,
          data: new Uint8ClampedArray(iw * ih * 4),
        }),
        putImageData: (img) => {
          captured = img;
        },
      }),
    }));
    terrainRef.current = captured;
    lastRenderRef.current = Date.now();
  };

  // 地形重绘节流:数据变更最多每秒一次,尾随定时保证最后变更被绘制。
  useEffect(() => {
    const elapsed = Date.now() - lastRenderRef.current;
    if (elapsed >= REFRESH_INTERVAL_MS) {
      rebuildTerrain();
      return;
    }
    timerRef.current = window.setTimeout(() => {
      timerRef.current = 0;
      rebuildTerrain();
    }, REFRESH_INTERVAL_MS - elapsed);
    return () => {
      if (timerRef.current !== 0) {
        window.clearTimeout(timerRef.current);
        timerRef.current = 0;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, dataVersion]);

  // 每次合成绘制:地形字节 + 视口指示矩形(§8.2)。
  const paint = () => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    const terrain = terrainRef.current;
    if (!canvas || !ctx || !terrain) {
      return;
    }
    const img = ctx.createImageData(MINIMAP_WIDTH, MINIMAP_HEIGHT);
    img.data.set(terrain.data);
    ctx.putImageData(img, 0, 0);
    if (viewport) {
      const worldW = doc.info.width * TILE_PX;
      const worldH = doc.info.height * TILE_PX;
      const sx = MINIMAP_WIDTH / worldW;
      const sy = MINIMAP_HEIGHT / worldH;
      const rx = viewport.worldX * sx;
      const ry = viewport.worldY * sy;
      const rw = Math.min(viewport.worldWidth, worldW - viewport.worldX) * sx;
      const rh = Math.min(viewport.worldHeight, worldH - viewport.worldY) * sy;
      ctx.fillStyle = "rgba(255, 255, 255, 0.25)";
      ctx.strokeStyle = "rgba(255, 255, 255, 0.9)";
      ctx.fillRect(rx, ry, rw, rh);
      ctx.strokeRect(rx, ry, rw, rh);
    }
  };
  useEffect(() => {
    paint();
  });

  // 点击/拖拽导航(§8.3):小地图 px → 世界 px。
  const navigate = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const rect = canvas.getBoundingClientRect();
    const fx = (e.clientX - rect.left) / rect.width;
    const fy = (e.clientY - rect.top) / rect.height;
    onNavigate(fx * doc.info.width * TILE_PX, fy * doc.info.height * TILE_PX);
  };

  return (
    <div className="absolute bottom-3 right-3 z-10 overflow-hidden rounded border border-zinc-600 bg-zinc-900/90 shadow-lg">
      <canvas
        ref={canvasRef}
        width={MINIMAP_WIDTH}
        height={MINIMAP_HEIGHT}
        className="block cursor-crosshair"
        onPointerDown={(e) => {
          draggingRef.current = true;
          e.currentTarget.setPointerCapture(e.pointerId);
          navigate(e);
        }}
        onPointerMove={(e) => {
          if (draggingRef.current) {
            navigate(e);
          }
        }}
        onPointerUp={() => {
          draggingRef.current = false;
        }}
      />
    </div>
  );
}
