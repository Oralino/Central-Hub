//! Central core. Modules follow brain/engineering/ARCHITECTURE.md: `providers` (event
//! contract and mock provider) and `extensions` (the Extensions tab, T-005)
//! and `chats` (sidebar import of other tools' chats, T-009, continued from the hub in
//! T-010 through the Claude Code and Antigravity CLI adapters) have code so far.

// The guards that keep one failure from closing the app (`catch_unwind` in `providers::process`, the
// drop guards in `subagents`) do nothing in a build that aborts on a panic (T-179).
#[cfg(panic = "abort")]
compile_error!("Central needs unwinding panics: don't set `panic = \"abort\"`.");

pub mod approvals;
pub mod artifacts;
pub mod browser;
pub mod chats;
pub mod claude_web;
pub mod extensions;
pub mod files;
pub mod gemini_web;
pub mod github;
mod guard;
pub mod harness;
pub mod local_models;
mod memory;
pub mod notify;
pub mod orchestrator;
pub mod phone;
pub mod providers;
pub mod ram;
pub mod rules;
mod run_dir;
pub mod store;
pub mod subagents;
pub mod system;
pub mod terminal;
pub mod tools;
mod tray;
pub mod updater;
pub mod usage;
pub mod workspace;

/// The commands that are `async fn`, sorted. Tauri runs those as tasks of its own, so they guard
/// themselves (`guard::answered`); every other command goes through `run_command`.
const ASYNC_COMMANDS: &[&str] = &[
    "apply_change",
    "archive_chat",
    "artifact_preview_ports",
    "browser_bounds",
    "browser_capture",
    "browser_close",
    "browser_dev_cmd",
    "browser_dev_drain",
    "browser_go",
    "browser_open",
    "central_api_status",
    "check_for_update",
    "check_team",
    "claude_artifact_source",
    "claude_artifacts_read",
    "claude_explore_read",
    "claude_web_bounds",
    "claude_web_close",
    "claude_web_go",
    "claude_web_open",
    "claude_web_open_external",
    "connect_central_api",
    "copy_antigravity_chat",
    "delete_chat",
    "delete_provider_key",
    "disconnect_central_api",
    "gemini_web_act",
    "gemini_web_bounds",
    "gemini_web_close",
    "gemini_web_go",
    "gemini_web_open",
    "gemini_web_open_external",
    "gemini_web_read",
    "install_update",
    "list_archived_chats",
    "list_chats",
    "load_transcript",
    "local_models",
    "merge_subagent",
    "preview_delete_chat",
    "provider_statuses",
    "rename_chat",
    "search_chats",
    "set_provider_key",
    "terminal_close",
    "terminal_is_busy",
    "terminal_open",
    "terminal_resize",
    "terminal_write",
    "unarchive_chat",
    "unload_local_model",
];

/// Lets only the app's own webview call Central's commands (T-154). The web pages Central shows are
/// webviews of the same window, and Tauri offers every command to a page it loads from the app's
/// own address, whichever webview shows it.
fn main_webview_only(
    commands: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    let commands = std::sync::Arc::new(commands);
    move |invoke| {
        if invoke.message.webview_ref().label() != "main" {
            invoke
                .resolver
                .reject("Only Central's own window can do this.");
            return true;
        }
        if ASYNC_COMMANDS.contains(&invoke.message.command()) {
            return commands(invoke);
        }
        let commands = std::sync::Arc::clone(&commands);
        tauri::async_runtime::spawn_blocking(move || run_command(&*commands, invoke));
        true
    }
}

/// Runs one command off the UI thread and answers its call even when it crashes: Tauri would leave
/// the call without an answer, and a button or chat waiting for it would wait until a restart
/// (T-183). Called by `main_webview_only`.
fn run_command(commands: &dyn Fn(tauri::ipc::Invoke) -> bool, invoke: tauri::ipc::Invoke) {
    let resolver = invoke.resolver.clone();
    let name = invoke.message.command().to_string();
    let error = match guard::caught(&format!("the command {name}"), || commands(invoke)) {
        Some(true) => return,
        Some(false) => format!("Central has no command {name}"),
        None => guard::COMMAND_CRASHED.into(),
    };
    // A crash while the answer was being sent leaves nothing to answer with.
    let _ = guard::caught("a command's answer", || resolver.reject(error));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // A CLI may start this program to ask about one of its own agents (T-139).
    if subagents::own_agents::run_hook() {
        return;
    }
    // A hub started by an agent chat (a dev app) must not pass that chat's session on to its CLIs (T-104).
    providers::process::scrub_parent_session_env();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        // Folder picker for new chats (T-011); only `open` is allowed in capabilities.
        .plugin(tauri_plugin_dialog::init())
        // Signed GitHub Releases auto-updater driven from `updater.rs` (T-054).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            use tauri::Manager;
            let roots = extensions::roots::Roots::from_env().ok_or("USERPROFILE is not set")?;
            let data_dir = app.path().app_data_dir()?;
            guard::log_panics(&data_dir);
            usage::quota::load_claude_reading(&data_dir);
            tools::load(&data_dir);
            rules::init(&data_dir, &roots.home);
            // Take a fresh Claude Code reading at launch so the chat box's usage chip is current
            // without a visit to the Usage page; tell the window when it lands.
            {
                use tauri::Emitter;
                let handle = app.handle().clone();
                let home = roots.home.clone();
                std::thread::spawn(move || {
                    if usage::quota::refresh_claude_at_launch(&home) {
                        let _ = handle.emit(usage::quota::CLAUDE_QUOTA_EVENT, ());
                    }
                });
            }
            app.manage(chats::ChatsState::new(roots.clone(), &data_dir));
            // Read Claude Code's default tools once, so chats can add its task tools (T-048).
            if let Some(exe) = chats::runs::find_claude(&roots.home) {
                let for_models = exe.clone();
                std::thread::spawn(move || providers::claude_cli::probe_default_tools(exe));
                // Its model list too, so the first picker open and chat names don't wait (T-131).
                std::thread::spawn(move || chats::claude_models::refresh(&for_models));
            }
            app.manage(chats::runs::ChatRuns::default());
            subagents::load_sessions(&data_dir);
            app.manage(subagents::Subagents::new(app.handle().clone(), &data_dir));
            app.manage(chats::workspace_info::WorkspaceBaselines::default());
            app.manage(extensions::suggest::for_app(
                app.handle(),
                &data_dir,
                &roots,
            ));
            app.manage(extensions::signin::SignIn::default());
            app.manage(extensions::ExtensionsState::new(
                roots.clone(),
                data_dir.clone(),
            ));
            app.manage(store::StoreState::new(data_dir.clone()));
            providers::central_api::init(&data_dir);
            app.manage(artifacts::preview::PreviewState::default());
            app.manage(artifacts::ArtifactsState::new(&data_dir));
            // Shells for terminal artifacts (T-076): none exist until the owner opens one.
            app.manage(terminal::TerminalState::default());
            // Browser artifact and its MCP server for the chat agents (T-067).
            app.manage(browser::BrowserState::default());
            // Claude's own Explore and Artifacts pages (T-088), kept out of BrowserState.
            app.manage(claude_web::ClaudeWebState::default());
            // Files only this run can answer for go in its own folder, so a second Central (a dev
            // app beside the installed one) leaves them alone (T-152).
            let run_dir = run_dir::prepare(&data_dir.join("runtime"));
            if let Err(e) = browser::mcp::start(app.handle().clone(), &run_dir) {
                eprintln!("central-hub: browser tools unavailable: {e}");
            }
            // Hidden pages are suspended, then discarded, so they stop costing memory (T-079).
            browser::start_memory_rules(app.handle().clone());
            app.manage(phone::PhoneState::new(&data_dir));
            // Windows toasts (T-090): shown only for what needs the owner, finished or failed
            // jobs, while the hub window is not the focused one.
            let notifier = std::sync::Arc::new(notify::Notifier::new(
                // The phones get what Windows shows (T-190).
                std::sync::Arc::new(phone::push::Everywhere(vec![
                    std::sync::Arc::new(notify::WindowsToasts::new(app.handle().clone())),
                    std::sync::Arc::new(app.state::<phone::PhoneState>().push()),
                ])),
                {
                    let handle = app.handle().clone();
                    std::sync::Arc::new(move || {
                        handle
                            .state::<store::StoreState>()
                            .get_settings()
                            .notifications
                    })
                },
                {
                    let handle = app.handle().clone();
                    std::sync::Arc::new(move || notify::owner_watching(&handle))
                },
            ));
            // "Ask every time" approvals (T-065): requests go to the UI as events; the
            // timeout is read from Settings for each request. A build-job worker's request
            // also blocks its task and job while it waits (T-090).
            let approvals = {
                use tauri::Emitter;
                let emitter = app.handle().clone();
                let settings = app.handle().clone();
                let broker_notifier = std::sync::Arc::clone(&notifier);
                let broker = approvals::Broker::new(
                    std::sync::Arc::new(move |event| {
                        if let Some(jobs) = emitter.try_state::<orchestrator::OrchestratorState>() {
                            orchestrator::blocked::sync_with_approval(&jobs, &event);
                        }
                        broker_notifier.broker_event(&event);
                        let _ = match event {
                            approvals::BrokerEvent::Requested(request) => {
                                emitter.emit("approval-requested", request)
                            }
                            approvals::BrokerEvent::Resolved(resolved) => {
                                emitter.emit("approval-resolved", resolved)
                            }
                        };
                    }),
                    std::sync::Arc::new(move || {
                        let s = settings.state::<store::StoreState>().get_settings();
                        approvals::Timeouts::from_minutes(s.approval_timeout_minutes.0)
                    }),
                );
                approvals::Approvals::new(broker, run_dir.join("approvals"))
            };
            app.manage(approvals.clone());
            // Strata models the hub starts (T-038): stop what a crash left running, then
            // watch the idle time.
            app.manage(providers::strata_runtime::StrataRuntime::new(
                data_dir.clone(),
            ));
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    handle
                        .state::<providers::strata_runtime::StrataRuntime>()
                        .clean_up_leftovers();
                });
                providers::strata_runtime::StrataRuntime::watch_idle(app.handle().clone());
            }
            app.manage(usage::UsageState::new(roots.clone(), data_dir.clone()));
            let jobs = orchestrator::OrchestratorState::new(roots.clone(), data_dir);
            // Real workers (T-012): Claude Code, Antigravity and the raw-model providers.
            orchestrator::launchers::register_real_providers(
                &jobs,
                roots,
                std::sync::Arc::new(providers::credentials::WindowsCredentialStore),
                {
                    let handle = app.handle().clone();
                    std::sync::Arc::new(move || {
                        let s = handle.state::<store::StoreState>().get_settings();
                        orchestrator::launchers::WorkerSettings {
                            permissions: s.worker_permissions,
                            cost_limit_usd: s.cost_limit_usd,
                            max_minutes: s.worker_max_minutes,
                            ollama_context: s.ollama_context_tokens,
                        }
                    })
                },
                Some(approvals),
            );
            // The owner's routing rules are read live from the settings at each assign (T-093).
            {
                let handle = app.handle().clone();
                jobs.set_routing_source(std::sync::Arc::new(move || {
                    handle.state::<store::StoreState>().get_settings().routing
                }));
            }
            // The saved worker permission mode, read when a worker run ends with refused steps.
            {
                let handle = app.handle().clone();
                jobs.set_permission_source(std::sync::Arc::new(move || {
                    handle
                        .state::<store::StoreState>()
                        .get_settings()
                        .worker_permissions
                }));
            }
            // Every worker usage delta is recorded and checked against the owner's limits;
            // a limit that is reached stops the job.
            let handle = app.handle().clone();
            jobs.set_usage_hook(std::sync::Arc::new(move |u| {
                let store = handle.state::<store::StoreState>();
                if let Some(why) = store.settings_blocked() {
                    // The owner's limits are unknown: stop rather than run unlimited.
                    return usage::LimitStatus::Exceeded {
                        reason: format!("{why}, so job limits are unknown; restart the hub"),
                        percent_used: 100.0,
                    };
                }
                let settings = store.get_settings();
                let limits = usage::LimitConfig {
                    max_tokens: settings.token_limit,
                    max_cost_usd: settings.cost_limit_usd,
                };
                usage::record_job_usage(
                    &handle.state::<usage::UsageState>(),
                    &limits,
                    u.job_id,
                    u.agent_id,
                    u.delta,
                    u.job_api_cost_usd,
                )
            }));
            // A job turning blocked, finished or failed may deserve a toast (T-090).
            let pr_notifier = std::sync::Arc::clone(&notifier);
            jobs.set_status_hook(std::sync::Arc::new(move |job, status| {
                notifier.job_status(job, status);
            }));
            // The pull request loop (T-091): push, open the PR, watch its checks, merge.
            let github = github::setup(
                app.handle(),
                jobs.clone(),
                std::sync::Arc::new(move |job, notice| pr_notifier.pr_notice(job, notice)),
            );
            app.manage(github);
            app.manage(jobs);
            app.manage(updater::UpdaterState::new(
                app.package_info().version.to_string(),
            ));
            updater::start_background_loop(app.handle().clone());
            // The CLI tools' own updates (T-132).
            tools::updates::start(app.handle().clone());
            // RAM of the hub, its agents and local models, every few seconds (T-063).
            ram::start(app.handle().clone());
            // Central on the owner's phone (T-188): starts only when the owner turned it on.
            phone::resume(app.handle());
            tray::setup_tray(app)?;
            Ok(())
        })
        .invoke_handler(main_webview_only(tauri::generate_handler![
            artifacts::artifact_tree,
            artifacts::artifact_read_file,
            artifacts::artifact_write_file,
            artifacts::artifact_diff,
            artifacts::artifact_revert_hunk,
            artifacts::artifact_reapply_hunk,
            artifacts::artifact_git_log,
            artifacts::artifact_commit,
            artifacts::artifact_commit_diff,
            artifacts::artifact_download,
            artifacts::artifact_download_bytes,
            artifacts::artifact_open_external,
            artifacts::repo::artifact_repo_url,
            artifacts::repo::artifact_open_repo,
            files::file_probe,
            files::file_read_text,
            files::file_serve,
            files::file_archive_list,
            files::file_doc_text,
            files::file_sheet,
            files::file_toml_json,
            files::file_reveal,
            terminal::terminal_open,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_close,
            terminal::terminal_is_busy,
            artifacts::preview::artifact_preview_ports,
            artifacts::preview::artifact_sandbox_url,
            browser::browser_open,
            browser::browser_bounds,
            browser::browser_go,
            browser::browser_close,
            browser::browser_set_owner,
            browser::browser_capture,
            browser::browser_dev_drain,
            browser::browser_dev_cmd,
            browser::browser_agent_pause,
            browser::phone::browser_phone_list,
            browser::phone::browser_phone_open,
            browser::phone::browser_phone_view,
            browser::phone::browser_phone_touch,
            artifacts::data::artifact_sqlite_schema,
            artifacts::data::artifact_sqlite_query,
            artifacts::data::artifact_read_workbook,
            artifacts::slides::artifact_read_deck,
            artifacts::slides::artifact_pptx_media,
            artifacts::slides::artifact_read_bytes,
            claude_web::claude_web_open,
            claude_web::claude_web_bounds,
            claude_web::claude_web_go,
            claude_web::claude_web_open_external,
            claude_web::claude_web_close,
            claude_web::data::claude_explore_read,
            claude_web::data::claude_artifacts_read,
            claude_web::data::claude_artifact_source,
            gemini_web::gemini_web_open,
            gemini_web::gemini_web_bounds,
            gemini_web::gemini_web_go,
            gemini_web::gemini_web_open_external,
            gemini_web::gemini_web_close,
            gemini_web::chat::gemini_web_read,
            gemini_web::chat::gemini_web_act,
            extensions::list_extensions,
            extensions::get_mcp_form,
            extensions::plan_change,
            extensions::apply_change,
            extensions::discard_plan,
            extensions::set_shared,
            extensions::reveal_extension,
            extensions::list_backups,
            extensions::suggest::list_extension_suggestions,
            extensions::suggest::set_extension_suggestion,
            extensions::suggest::plan_extension,
            extensions::discover::browse_extensions,
            extensions::discover::refresh_extension_catalogue,
            extensions::discover::search_community_extensions,
            extensions::discover::read_pasted_extension,
            extensions::discover::list_extension_updates,
            extensions::discover::plan_extension_update,
            extensions::signin::extension_sign_in,
            extensions::signin::plugin_sign_in_state,
            extensions::signin::extension_try,
            extensions::signin::extension_sign_in_cancel,
            chats::list_chats,
            chats::load_transcript,
            chats::copy_antigravity_chat,
            chats::list_archived_chats,
            chats::search::search_chats,
            chats::archive_chat,
            chats::unarchive_chat,
            chats::rename_chat,
            chats::chat_title,
            chats::preview_delete_chat,
            chats::delete_chat,
            chats::runs::send_chat_message,
            chats::composer::list_composer_commands,
            chats::composer::list_chat_files,
            chats::composer::save_chat_attachment,
            chats::composer::delete_chat_attachment,
            chats::runs::cancel_chat_run,
            chats::runs::list_active_chat_runs,
            rules::get_rules_overview,
            rules::suggested_rule_files,
            rules::get_chat_rules,
            subagents::check_team,
            subagents::get_chat_team,
            subagents::choose_team_budget,
            subagents::get_subagent_log,
            subagents::cancel_subagent,
            subagents::merge_subagent,
            chats::runs::steer_chat_run,
            chats::branches::list_branches,
            chats::branches::switch_branch,
            chats::moves::move_chat_to_branch,
            chats::moves::create_chat_branch,
            chats::worktrees::open_chat_branch,
            chats::worktrees::list_chat_worktrees,
            chats::worktrees::create_chat_worktree,
            chats::worktrees::chat_worktree_status,
            chats::worktrees::chat_worktree_create_pr,
            chats::worktrees::chat_worktree_merge_targets,
            chats::worktrees::chat_worktree_merge,
            chats::worktrees::chat_worktree_branch_fate,
            chats::worktrees::remove_chat_worktree,
            chats::worktrees::chat_worktree_settings,
            chats::worktrees::set_chat_worktree_setup,
            chats::worktrees::chat_worktree_folder,
            chats::worktrees::set_chat_worktree_folder,
            chats::workspace_info::get_chat_changes,
            chats::workspace_info::get_chat_environment,
            chats::runs::stop_background_task,
            chats::task_output::read_background_output,
            chats::runs::reconnect_mcp_server,
            chats::runs::start_chat,
            chats::runs::list_models,
            chats::model_options::set_model_options,
            chats::model_options::ollama_apply_keep_alive,
            chats::runs::get_chat_handoff,
            chats::runs::get_chat_context,
            chats::stats::get_chat_spend,
            chats::stats::list_chat_subagents,
            chats::stats::get_chat_stats,
            chats::runs::refresh_chat_handoff,
            chats::runs::switch_chat_model,
            ram::ram_overview,
            store::list_rosters,
            store::save_roster,
            store::delete_roster,
            store::get_settings,
            store::save_settings,
            store::backgrounds::import_theme_background,
            store::backgrounds::delete_theme_background,
            store::backgrounds::theme_background_path,
            orchestrator::start_job,
            orchestrator::get_job,
            orchestrator::list_jobs,
            orchestrator::cancel_job,
            orchestrator::retry_blocked_task,
            orchestrator::dismiss_blocked_task,
            orchestrator::cancel_agent,
            orchestrator::job_take_over,
            orchestrator::job_hand_back,
            orchestrator::routing::routing_preview,
            orchestrator::review::get_review_state,
            orchestrator::review::set_review_config,
            orchestrator::review::start_review,
            orchestrator::review::stop_review,
            orchestrator::review::add_review_comment,
            orchestrator::review::dismiss_review_comment,
            orchestrator::review::override_review_verdict,
            orchestrator::review::start_qa,
            orchestrator::review::skip_review,
            orchestrator::review::skip_qa,
            orchestrator::review::send_qa_failure_to_worker,
            orchestrator::review::complete_job_after_review,
            github::get_github_account,
            github::set_github_account,
            github::build_pr_draft,
            github::create_pr,
            github::refresh_pr_checks,
            github::dismiss_unreadable_pr,
            github::pr_check_log,
            github::send_ci_failure_to_worker,
            github::send_diff_comments_to_worker,
            github::merge_pr,
            github::job_diff,
            usage::get_usage_summary,
            usage::get_usage_series,
            usage::get_provider_quotas,
            usage::check_claude_quota,
            providers::provider_statuses,
            providers::central_api::central_api_status,
            providers::central_api::connect_central_api,
            providers::central_api::disconnect_central_api,
            tools::tool_setup_statuses,
            tools::tool_set_path,
            tools::tool_clear_path,
            tools::tool_install,
            tools::tool_install_cancel,
            tools::updates::tool_check_updates,
            tools::updates::tool_update_now,
            system::system_memory,
            system::list_system_fonts,
            system::model_memory_need,
            system::ollama_loaded,
            system::ollama_set_loaded,
            system::unload_other_local_models,
            local_models::local_models,
            local_models::unload_local_model,
            providers::strata_runtime::strata_models,
            providers::strata_runtime::strata_runs,
            providers::strata_runtime::strata_load,
            providers::strata_runtime::strata_asks,
            providers::strata_runtime::strata_ask_decline,
            providers::strata_runtime::strata_saved_loads,
            providers::strata_runtime::strata_save_load,
            providers::strata_runtime::strata_stop,
            providers::grok::grok_sign_in,
            providers::credentials::set_provider_key,
            providers::credentials::delete_provider_key,
            updater::get_updater_state,
            updater::check_for_update,
            updater::get_active_work_counts,
            updater::install_update,
            approvals::list_approvals,
            approvals::answer_approval,
            notify::needs_you_list,
            phone::phone_status,
            phone::phone_tailscale,
            phone::phone_set_enabled,
            phone::phone_start_pairing,
            phone::phone_stop_pairing,
            phone::phone_remove,
            phone::phone_set_confirm,
        ]))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                tray::on_close_requested(window, api);
            }
            memory::on_window_event(window, event);
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // Quitting kills every terminal shell and what it started (T-076), and denies every
            // pending approval, so no CLI is left waiting (T-065).
            if let tauri::RunEvent::Exit = event {
                use tauri::Manager;
                app.state::<terminal::TerminalState>().kill_all();
                if let Some(a) = app.try_state::<approvals::Approvals>() {
                    a.shutdown();
                }
            }
        });
}
