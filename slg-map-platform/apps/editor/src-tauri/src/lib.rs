//! editor Tauri 应用库入口与 command 注册。

mod commands;

/// T0 IPC 通路验证命令。
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {name}! 来自 Rust 的问候(M1-T0 IPC 验证)。")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::map_io::list_chunks,
            commands::map_io::load_chunk,
            commands::map_io::load_map_pkg,
            commands::map_gen::generate_map,
            commands::map_gen::validate_map,
            commands::map_gen::export_map
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
