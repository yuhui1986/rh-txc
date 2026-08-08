//! editor Tauri 应用库入口与 command 注册。

mod commands;
mod workshop;

/// T0 IPC 通路验证命令。
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {name}! 来自 Rust 的问候(M1-T0 IPC 验证)。")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(commands::sandbox::SandboxState::default())
        .manage(commands::workshop::WorkshopState::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::map_io::list_chunks,
            commands::map_io::load_chunk,
            commands::map_io::load_map_pkg,
            commands::map_gen::generate_map,
            commands::map_gen::validate_map,
            commands::map_gen::export_map,
            commands::faction::list_factions,
            commands::faction::save_factions,
            commands::faction::load_factions,
            commands::victory::load_victory,
            commands::victory::save_victory,
            commands::victory::load_events,
            commands::victory::save_events,
            commands::entities::load_entities,
            commands::entities::save_entities,
            commands::sandbox::sandbox_start,
            commands::sandbox::sandbox_tick,
            commands::sandbox::sandbox_occupy,
            commands::sandbox::sandbox_move,
            commands::sandbox::sandbox_pause,
            commands::sandbox::sandbox_resume,
            commands::sandbox::sandbox_reset,
            commands::sandbox::sandbox_snapshot,
            commands::sandbox::sandbox_set_auto_tick,
            commands::m12_analysis::analyze_faction_balance,
            commands::m12_analysis::simulate_expansion_cmd,
            commands::m12_analysis::check_city_reachability_cmd,
            commands::workshop::workshop_init,
            commands::workshop::workshop_list,
            commands::workshop::workshop_search,
            commands::workshop::workshop_import,
            commands::workshop::workshop_export,
            commands::workshop::workshop_delete,
            commands::workshop::workshop_rate,
            commands::workshop::workshop_get_ratings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
