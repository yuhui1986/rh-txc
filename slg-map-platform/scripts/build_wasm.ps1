# M4-T0: 构建 map-core WASM 模块(设计 §4.3)。
# 前置:wasm-pack、rustup target wasm32-unknown-unknown、zig C 工具链
# (zstd-sys 编译 wasm32 所需,见 .cargo/config.toml [env] 与 scripts/zig-cc.exe)。
# 注意:wasm-pack 0.13.1 + cargo 1.97 不兼容 --out-dir(会原样传给 cargo build 报错),
# 因此先构建到 crates/map-core/pkg,再整体移动到 apps/client/src/wasm/pkg。
# 输出:apps/client/src/wasm/pkg(已加入 .gitignore)。
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

wasm-pack build crates/map-core --target web --features wasm
if ($LASTEXITCODE -ne 0) { throw "wasm-pack build failed with exit code $LASTEXITCODE" }

$src = Join-Path $root 'crates\map-core\pkg'
$dest = Join-Path $root 'apps\client\src\wasm\pkg'
if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Split-Path $dest -Parent) | Out-Null
Move-Item $src $dest
Write-Host 'wasm-pack build OK -> apps/client/src/wasm/pkg'