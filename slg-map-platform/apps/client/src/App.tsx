// M4 客户端应用外壳:标题栏 + 全屏画布。
import GameCanvas from "./components/GameCanvas";

export default function App() {
  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <header
        style={{
          padding: "6px 12px",
          borderBottom: "1px solid #30363d",
          display: "flex",
          gap: 12,
          alignItems: "baseline",
          flexShrink: 0,
        }}
      >
        <strong>SLG 地图客户端</strong>
        <span style={{ color: "#8b949e", fontSize: 12 }}>
          M4 原型 — WASM 解码 · 视口流式加载 · 拖拽平移 · 滚轮缩放 · WASD/方向键平移
        </span>
      </header>
      <GameCanvas />
    </div>
  );
}