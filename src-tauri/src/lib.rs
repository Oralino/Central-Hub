//! Central Hub core. Modules follow brain/engineering/ARCHITECTURE.md; only `providers`
//! has code so far (the event contract and the mock provider).

pub mod harness;
mod memory;
pub mod orchestrator;
pub mod providers;
pub mod store;
pub mod usage;
pub mod workspace;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .on_window_event(memory::on_window_event)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
