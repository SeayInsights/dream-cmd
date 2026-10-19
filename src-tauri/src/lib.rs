pub mod commands;

use commands::intelligence::{get_capabilities, get_contract_atlas, get_evidence, get_freshness};
use commands::projects::{get_approvals, get_projects, get_work_orders};
use commands::status::{get_adapters, get_status};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_adapters,
            get_projects,
            get_work_orders,
            get_approvals,
            get_capabilities,
            get_freshness,
            get_evidence,
            get_contract_atlas,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
