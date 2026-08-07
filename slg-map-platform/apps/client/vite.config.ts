/// <reference types="vitest/config" />
// M4 客户端 vite 配置。要点(设计 §10.7):server.headers 支持 WASM;
// /runtime/* 开发期静态服务指向 M3 导出产物 target/runtime/;
// T2:/ws 挂载 WebSocket 模拟服务端(mock-server.mjs,零依赖)。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import type { Plugin } from "vite";
import { attachMockServer } from "./mock-server.mjs";
import type { UpgradeCapableServer } from "./mock-server.mjs";

const CLIENT_ROOT = path.dirname(fileURLToPath(import.meta.url));
const RUNTIME_DIR = path.resolve(CLIENT_ROOT, "../../target/runtime");

function contentTypeOf(file: string): string {
  return path.extname(file) === ".json"
    ? "application/json; charset=utf-8"
    : "application/octet-stream";
}

/** 把 /runtime/* 映射到 target/runtime/* 的静态文件中间件(仅限开发/preview)。 */
function serveRuntime(): Plugin {
  const handler = (req: any, res: any, next: () => void): void => {
    const url: string = req.url ?? "";
    if (!url.startsWith("/runtime/")) {
      next();
      return;
    }
    const rel = decodeURIComponent(url.slice("/runtime/".length).split("?")[0]);
    if (rel.length === 0 || rel.includes("..") || path.isAbsolute(rel)) {
      res.statusCode = 400;
      res.end("bad path");
      return;
    }
    const file = path.join(RUNTIME_DIR, rel);
    if (!file.startsWith(RUNTIME_DIR) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
      res.statusCode = 404;
      res.end("not found");
      return;
    }
    res.statusCode = 200;
    res.setHeader("Content-Type", contentTypeOf(file));
    res.setHeader("Content-Length", fs.statSync(file).size);
    fs.createReadStream(file).pipe(res);
  };
  return {
    name: "m4-serve-runtime",
    configureServer(server) {
      server.middlewares.use(handler);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handler);
    },
  };
}

/** T2:开发/preview 期把 WebSocket 模拟服务端挂载到 /ws(与 vite HMR ws 路径互不干扰)。 */
interface WsHostServer {
  httpServer: unknown;
  config: { logger: { info: (msg: string) => void } };
}

function mockWsServer(): Plugin {
  const attach = (server: WsHostServer): void => {
    const httpServer = server.httpServer as (UpgradeCapableServer & { __m4MockWs?: boolean }) | null;
    if (httpServer && !httpServer.__m4MockWs) {
      attachMockServer(httpServer, {
        path: "/ws",
        runtimeDir: RUNTIME_DIR,
        log: (m) => server.config.logger.info(`[mock-ws] ${m}`),
      });
      httpServer.__m4MockWs = true;
    }
  };
  return {
    name: "m4-mock-ws",
    configureServer: attach,
    configurePreviewServer: attach,
  };
}

export default defineConfig({
  plugins: [react(), serveRuntime(), mockWsServer()],
  server: {
    port: 5173,
    headers: {
      // WASM 支持(§10.7):为后续共享内存/线程化预留跨源隔离头。
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "require-corp",
    },
  },
  // .wasm 按静态资源处理;wasm-pack 产物经 src/wasm/pkg 源码路径引入,不参与依赖预构建。
  assetsInclude: ["**/*.wasm"],
  build: {
    target: "es2022",
  },
  test: {
    environment: "node",
    passWithNoTests: true,
  },
});