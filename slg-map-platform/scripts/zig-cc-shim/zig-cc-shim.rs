//! M4-T0: cc-rs -> zig cc 参数适配 shim。
//!
//! 背景:cc-rs(cc crate 1.4.0)对 Clang 家族编译器无条件追加
//! `--target=wasm32-unknown-unknown`,而 zig cc 无法解析该 triple
//! (UnknownOperatingSystem),需改写为 `-target wasm32-freestanding`。
//! 批处理(.cmd)wrapper 会按 `=` 拆分参数(-DXXX=0 被拆成两个参数),
//! 故用原生 shim 做参数翻译。
//!
//! zig 路径:优先环境变量 SLG_ZIG_EXE,默认 D:\AI\zig-x86_64-windows-0.16.0。

use std::env;
use std::process::Command;

const DEFAULT_ZIG: &str = r"D:\AI\zig-x86_64-windows-0.16.0\zig-x86_64-windows-0.16.0\zig.exe";

fn translate(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--target" {
            // "--target" "<triple>" 两参形式:跳过 triple。
            out.push("-target".to_string());
            out.push("wasm32-freestanding".to_string());
            i += 2;
            continue;
        }
        if a.starts_with("--target=") {
            out.push("-target".to_string());
            out.push("wasm32-freestanding".to_string());
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

fn main() {
    let zig = env::var("SLG_ZIG_EXE").unwrap_or_else(|_| DEFAULT_ZIG.to_string());
    let args: Vec<String> = env::args().skip(1).collect();
    let translated = translate(&args);
    let status = Command::new(&zig)
        .arg("cc")
        .args(&translated)
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn zig cc: {}", e));
    std::process::exit(status.code().unwrap_or(1));
}