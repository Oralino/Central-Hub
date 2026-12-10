//! Central Hub core. Modules follow brain/engineering/ARCHITECTURE.md: `providers` (event
//! contract and mock provider) and `extensions` (the Extensions tab, T-005)
//! and `chats` (sidebar import of other tools' chats, T-009, continued from the hub in
//! T-010 through the Claude Code and Antigravity CLI adapters) have code so far.

pub mod chats;
pub mod extensions;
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
        // Folder picker for new chats (T-011); only `open` is allowed in capabilities.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            use tauri::Manager;
            let roots = extensions::roots::Roots::from_env().ok_or("USERPROFILE is not set")?;
            let data_dir = app.path().app_data_dir()?;
            app.manage(chats::ChatsState::new(roots.clone()));
            app.manage(chats::runs::ChatRuns::default());
            app.manage(extensions::ExtensionsState::new(
                roots.clone(),
                data_dir.clone(),
            ));
            app.manage(store::StoreState::new(data_dir.clone()));
            app.manage(
                usage::UsageState::new(roots.clone(), data_dir.clone())
                    .map_err(std::io::Error::other)?,
            );
            app.manage(orchestrator::OrchestratorState::new(roots, data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            extensions::list_extensions,
            extensions::get_mcp_form,
            extensions::plan_change,
            extensions::apply_change,
            extensions::discard_plan,
            extensions::set_shared,
            extensions::reveal_extension,
            extensions::list_backups,
            chats::list_chats,
            chats::load_transcript,
            chats::runs::send_chat_message,
            chats::runs::cancel_chat_run,
            chats::runs::start_chat,
            chats::runs::list_models,
            store::list_rosters,
            store::save_roster,
            store::delete_roster,
            store::get_settings,
            store::save_settings,
            orchestrator::start_job,
            orchestrator::get_job,
            orchestrator::list_jobs,
            orchestrator::cancel_job,
            orchestrator::cancel_agent,
            usage::get_usage_summary,
            usage::get_provider_quotas,
            providers::provider_statuses,
            providers::credentials::set_provider_key,
            providers::credentials::delete_provider_key,
        ])
        .on_window_event(memory::on_window_event)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
