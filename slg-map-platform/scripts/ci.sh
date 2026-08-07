#!/usr/bin/env bash
set -euo pipefail
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# 性能 CI 兜底(架构评审 G-6 / M1 §10-T5):chunk 编解码耗时回归阈值
cargo run --release -q -p editor --bin perf_smoke