// Tauri 入口:Windows 发布构建隐藏控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    editor::run();
}
