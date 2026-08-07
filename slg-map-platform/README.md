# slg-map-platform

率土 like 大地图平台:地图编辑器、游戏客户端、游戏服务端共用一份 Rust 核心库
`map-core`(native / WASM 双形态)。整体架构见
[`docs/技术架构设计.md`](docs/技术架构设计.md),当前处于 M0 阶段(monorepo
脚手架 + Chunk 二进制格式读写),详见 [`docs/M0-详细设计.md`](docs/M0-详细设计.md)。

## 结构

- `crates/map-core` —— 核心库:Chunk 数据模型、format_version=1 二进制格式编解码、文件读写
- `crates/map-cli` —— 命令行工具:chunk info / chunk verify

## 快速开始

```bash
# 构建整个 workspace
cargo build --workspace

# 运行全部测试(map-core 单测 + codec/io 集成测试)
cargo test --workspace

# 生成确定性 demo chunk,输出到 target/demo/c_0032_0017.bin
cargo run -p map-core --example make_demo_chunk

# CLI:查看 chunk 摘要(magic / format_version / cx / cy / crc32 / tiles)
cargo run -p map-cli -- chunk info target/demo/c_0032_0017.bin

# CLI:校验一个或多个 chunk 文件,逐行输出 OK/FAIL(全过 exit 0,任一失败 exit 1)
cargo run -p map-cli -- chunk verify target/demo/c_0032_0017.bin
```

## 质量门

提交代码前必须运行质量门并保持全绿:

```bash
bash scripts/ci.sh
```

依次执行:`cargo fmt --all -- --check`(格式)、
`cargo clippy --workspace --all-targets -- -D warnings`(静态检查)、
`cargo test --workspace`(全部测试)。
