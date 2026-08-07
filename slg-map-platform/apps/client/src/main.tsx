// 入口:不使用 StrictMode,避免开发模式下 PixiJS 上下文双重初始化。
import { createRoot } from "react-dom/client";
import App from "./App";

const rootEl = document.getElementById("root");
if (!rootEl) {
  throw new Error("#root not found");
}
createRoot(rootEl).render(<App />);