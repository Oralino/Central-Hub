//! What a paired phone may do (T-188): one decision for every command in `lib.rs`. `server`
//! asks `rule` before anything runs; a command without an entry is refused, and the test below
//! fails when a new command has none, so each desktop feature gets a phone decision on purpose.

use serde_json::Value;

/// The decision for one command.
#[derive(Clone, Copy)]
pub enum Rule {
    /// Runs for any paired phone.
    Yes,
    /// Needs a fingerprint or face on the phone first, unless the owner turned that off.
    Confirm,
    /// Needs it only when these arguments make it risky.
    ConfirmIf(fn(&Value) -> bool),
    /// Starts a job: needs it when review or QA is off, or while the owner's build-job workers have
    /// Full access (a setting, not an argument).
    StartsJob,
    /// Talks into a running reply: needs it when that reply has Full access.
    Steers,
    /// Files: only in a folder Central works in, named by this argument (or `x-folder` header).
    InFolder(&'static str),
    /// The same, and a confirmation: writing a file can put code on the PC.
    InFolderConfirm(&'static str),
    /// Opens a terminal, after a confirmation. The phone may then use that one.
    OpensTerminal,
    /// Uses a terminal this phone opened itself.
    OwnTerminal,
    /// Opens a page in a chat's browser, after a confirmation.
    OpensPage,
    /// Uses a page: confirmed once per phone and page.
    Page,
    /// Never from a phone; the text says why and is shown there.
    Desktop(&'static str),
}

const PC_SCREEN: Rule = Rule::Desktop("This opens something on the PC's own screen.");
const PHONES: Rule = Rule::Desktop("Phones are managed in Central on the PC.");

/// Full access lets an agent run any command without asking, so choosing it is confirmed. Anything
/// but a known safe mode counts: serde also reads `{"fullAccess": null}` as Full access.
fn full_access(args: &Value) -> bool {
    !is_safe_mode(&args["mode"])
}

/// Auto counts as safe: its checker decides, and a phone can allow a command from its card anyway
/// (T-209). Also used by `server` on the workers' setting.
pub fn is_safe_mode(mode: &Value) -> bool {
    matches!(mode.as_str(), Some("auto" | "ask" | "acceptEdits" | "plan"))
}

/// A blocked task can be retried with Full access for that run.
fn retry_with_full_access(args: &Value) -> bool {
    args["allowFullAccess"] != false
}

/// Turning review or QA off during a job skips them.
fn drops_a_check(args: &Value) -> bool {
    args["review"] != true || args["qa"] != true
}

/// A job can also be started with review or QA off; left out, they are on.
pub fn starts_without_a_check(args: &Value) -> bool {
    ["review", "qa"]
        .iter()
        .any(|check| args["request"][check] == false)
}

/// The decision for `cmd`, or None when it is unknown (refused).
pub fn rule(cmd: &str) -> Option<Rule> {
    use Rule::{Confirm, ConfirmIf, Desktop, Yes};
    Some(match cmd {
        // Chats: reading, talking, steering.
        "list_chats"
        | "load_transcript"
        | "list_archived_chats"
        | "search_chats"
        | "chat_title"
        | "rename_chat"
        | "archive_chat"
        | "unarchive_chat"
        | "copy_antigravity_chat"
        | "preview_delete_chat"
        | "cancel_chat_run"
        | "list_active_chat_runs"
        | "list_composer_commands"
        | "get_chat_rules"
        | "check_team"
        | "get_chat_team"
        | "choose_team_budget"
        | "get_subagent_log"
        | "cancel_subagent"
        | "get_chat_changes"
        | "get_chat_environment"
        | "stop_background_task"
        | "read_background_output"
        | "reconnect_mcp_server"
        | "list_models"
        | "set_model_options"
        | "ollama_apply_keep_alive"
        | "get_chat_handoff"
        | "get_chat_context"
        | "get_chat_spend"
        | "list_chat_subagents"
        | "get_chat_stats"
        | "refresh_chat_handoff" => Yes,
        "send_chat_message" | "start_chat" | "switch_chat_model" => ConfirmIf(full_access),
        "steer_chat_run" => Rule::Steers,
        "delete_chat" | "merge_subagent" => Confirm,
        "list_chat_files" | "save_chat_attachment" => Rule::InFolder("folder"),
        "delete_chat_attachment" => Rule::InFolderConfirm("folder"),

        // Branches and worktrees. The setup command is a shell command Central runs later.
        "list_branches"
        | "switch_branch"
        | "move_chat_to_branch"
        | "create_chat_branch"
        | "open_chat_branch"
        | "list_chat_worktrees"
        | "create_chat_worktree"
        | "chat_worktree_status"
        | "chat_worktree_merge_targets"
        | "chat_worktree_branch_fate"
        | "chat_worktree_settings"
        | "chat_worktree_folder" => Yes,
        "chat_worktree_create_pr"
        | "chat_worktree_merge"
        | "remove_chat_worktree"
        | "set_chat_worktree_setup"
        | "set_chat_worktree_folder" => Confirm,

        // Jobs, review and pull requests.
        "get_job"
        | "list_jobs"
        | "cancel_job"
        | "dismiss_blocked_task"
        | "cancel_agent"
        | "job_take_over"
        | "job_hand_back"
        | "routing_preview"
        | "get_review_state"
        | "start_review"
        | "stop_review"
        | "add_review_comment"
        | "dismiss_review_comment"
        | "start_qa"
        | "send_qa_failure_to_worker"
        | "job_diff"
        | "get_github_account"
        | "build_pr_draft"
        | "refresh_pr_checks"
        | "pr_check_log"
        | "send_ci_failure_to_worker"
        | "send_diff_comments_to_worker" => Yes,
        "start_job" => Rule::StartsJob,
        "retry_blocked_task" => ConfirmIf(retry_with_full_access),
        "set_review_config" => ConfirmIf(drops_a_check),
        "override_review_verdict"
        | "skip_review"
        | "skip_qa"
        | "complete_job_after_review"
        | "create_pr"
        | "merge_pr"
        | "set_github_account" => Confirm,
        // Hiding an unreadable PR stops polling until a manual refresh on the PC.
        "dismiss_unreadable_pr" => {
            Desktop("Unreadable pull requests are dismissed in Central on the PC.")
        }

        // What waits for the owner.
        "list_approvals" | "answer_approval" | "needs_you_list" => Yes,

        // Roster, usage, the computer and local models.
        "list_rosters"
        | "save_roster"
        | "get_usage_summary"
        | "get_usage_series"
        | "get_provider_quotas"
        | "check_claude_quota"
        | "provider_statuses"
        | "central_api_status"
        | "ram_overview"
        | "system_memory"
        | "model_memory_need"
        | "ollama_loaded"
        | "ollama_set_loaded"
        | "unload_other_local_models"
        | "local_models"
        | "unload_local_model"
        | "strata_models"
        | "strata_runs"
        | "strata_load"
        | "strata_asks"
        | "strata_ask_decline"
        | "strata_saved_loads"
        | "strata_save_load"
        | "strata_stop" => Yes,
        "delete_roster" => Confirm,

        // Settings, keys, tools, extensions and updates change what runs on the PC.
        "get_settings"
        | "get_rules_overview"
        | "suggested_rule_files"
        | "tool_setup_statuses"
        | "tool_install_cancel"
        | "get_updater_state"
        | "check_for_update"
        | "get_active_work_counts"
        | "list_extensions"
        | "get_mcp_form"
        | "plan_change"
        // The preview of a suggested extension, and what its card says. Adding is `apply_change`.
        | "plan_extension"
        | "plan_extension_update"
        | "browse_extensions"
        | "refresh_extension_catalogue"
        | "search_community_extensions"
        | "read_pasted_extension"
        | "list_extension_updates"
        | "list_extension_suggestions"
        | "set_extension_suggestion"
        // Only says whether a plugin still needs a sign-in; the sign-in itself is the PC's (T-214).
        | "plugin_sign_in_state"
        | "discard_plan"
        | "list_backups" => Yes,
        "save_settings"
        | "set_provider_key"
        | "delete_provider_key"
        | "connect_central_api"
        | "disconnect_central_api"
        | "tool_set_path"
        | "tool_clear_path"
        | "tool_install"
        | "tool_check_updates"
        | "tool_update_now"
        | "install_update"
        | "apply_change"
        | "set_shared" => Confirm,
        // The sign-in page opens in the PC's browser (T-211).
        "extension_try" => Desktop("A new server is tried out in Central on the PC."),
        "extension_sign_in" | "extension_sign_in_cancel" | "grok_sign_in" => PC_SCREEN,
        "list_system_fonts"
        | "import_theme_background"
        | "delete_theme_background"
        | "theme_background_path" => Desktop("The PC's look is set on the PC."),

        // Files, terminal and browser take a folder or an id from the page, so `grants` checks it.
        "terminal_open" => Rule::OpensTerminal,
        "terminal_write" | "terminal_resize" | "terminal_close" | "terminal_is_busy" => {
            Rule::OwnTerminal
        }
        "browser_phone_list" => Yes,
        "browser_phone_open" => Rule::OpensPage,
        "browser_phone_view" | "browser_phone_touch" | "browser_go" => Rule::Page,
        "artifact_write_file" | "artifact_revert_hunk" | "artifact_reapply_hunk" => {
            Rule::InFolderConfirm("root")
        }
        "artifact_preview_ports" => Yes,
        "artifact_sandbox_url" => PC_SCREEN,
        "artifact_open_external"
        | "artifact_open_repo"
        | "artifact_download"
        | "artifact_download_bytes"
        | "file_reveal"
        | "reveal_extension" => PC_SCREEN,
        "artifact_tree"
        | "artifact_read_file"
        | "artifact_diff"
        | "artifact_git_log"
        | "artifact_commit"
        | "artifact_commit_diff"
        | "artifact_repo_url"
        | "artifact_sqlite_schema"
        | "artifact_sqlite_query"
        | "artifact_read_workbook"
        | "artifact_read_deck"
        | "artifact_pptx_media"
        | "artifact_read_bytes"
        | "file_probe"
        | "file_read_text"
        | "file_serve"
        | "file_archive_list"
        | "file_doc_text"
        | "file_sheet"
        | "file_toml_json" => Rule::InFolder("root"),
        "browser_open"
        | "browser_bounds"
        | "browser_close"
        | "browser_set_owner"
        | "browser_capture"
        | "browser_dev_drain"
        | "browser_dev_cmd"
        | "browser_agent_pause" => PC_SCREEN,
        c if c.starts_with("claude_") => PC_SCREEN,
        c if c.starts_with("gemini_web_") => PC_SCREEN,

        c if c.starts_with("phone_") => PHONES,
        _ => return None,
    })
}

/// Core events a phone receives. Terminal events go only to the phone that opened the terminal.
pub const EVENTS: &[&str] = &[
    "chat-event",
    "chat-moved",
    "chats-changed",
    "subagent-event",
    "job-event",
    "approval-requested",
    "approval-resolved",
    "extension-suggestions",
    "claude-quota-updated",
    "ram-sample",
    "strata-asks",
    "strata-run",
    "tool-install",
    "tool-update",
    "updater-status",
    "terminal-output",
    "terminal-exit",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every command registered in `lib.rs`, read from its source.
    fn registered() -> Vec<String> {
        let source = include_str!("../lib.rs");
        let start = source.find("generate_handler![").expect("handler list") + 18;
        let end = start + source[start..].find("])").expect("end of the list");
        source[start..end]
            .split(',')
            .map(|c| c.trim().rsplit("::").next().unwrap_or("").to_string())
            .filter(|c| !c.is_empty())
            .collect()
    }

    #[test]
    fn every_command_has_a_phone_decision() {
        let commands = registered();
        assert!(commands.len() > 200, "found only {}", commands.len());
        let missing: Vec<_> = commands.iter().filter(|c| rule(c).is_none()).collect();
        assert!(
            missing.is_empty(),
            "Decide in phone/policy.rs whether a phone may use: {missing:?}"
        );
    }

    #[test]
    fn unknown_and_plugin_commands_are_refused() {
        for cmd in ["", "nope", "plugin:event|emit", "plugin:opener|open_path"] {
            assert!(rule(cmd).is_none(), "{cmd}");
        }
    }

    #[test]
    fn risky_commands_are_never_plain_yes() {
        for cmd in [
            "merge_pr",
            "merge_subagent",
            "chat_worktree_merge",
            "remove_chat_worktree",
            "complete_job_after_review",
            "delete_chat",
            "save_settings",
            "set_provider_key",
            "connect_central_api",
            "apply_change",
            "tool_set_path",
            "set_chat_worktree_setup",
            "install_update",
        ] {
            assert!(matches!(rule(cmd), Some(Rule::Confirm)), "{cmd}");
        }
        for cmd in [
            "artifact_write_file",
            "artifact_revert_hunk",
            "artifact_reapply_hunk",
            "delete_chat_attachment",
        ] {
            assert!(matches!(rule(cmd), Some(Rule::InFolderConfirm(_))), "{cmd}");
        }
        for cmd in ["phone_set_confirm", "phone_start_pairing", "browser_open"] {
            assert!(matches!(rule(cmd), Some(Rule::Desktop(_))), "{cmd}");
        }
    }

    #[test]
    fn hidden_risky_options_are_confirmed() {
        let risky = |cmd: &str, args: Value| match rule(cmd) {
            Some(Rule::ConfirmIf(f)) => f(&args),
            _ => panic!("{cmd}"),
        };
        assert!(risky(
            "retry_blocked_task",
            json!({ "allowFullAccess": true })
        ));
        assert!(risky("retry_blocked_task", json!({})));
        assert!(!risky(
            "retry_blocked_task",
            json!({ "allowFullAccess": false })
        ));
        assert!(risky(
            "set_review_config",
            json!({ "review": false, "qa": true })
        ));
        assert!(!risky(
            "set_review_config",
            json!({ "review": true, "qa": true })
        ));
        assert!(matches!(rule("start_job"), Some(Rule::StartsJob)));
        assert!(matches!(rule("steer_chat_run"), Some(Rule::Steers)));
    }

    #[test]
    fn full_access_is_confirmed_and_other_modes_are_not() {
        for cmd in ["start_chat", "send_chat_message", "switch_chat_model"] {
            let Some(Rule::ConfirmIf(risky)) = rule(cmd) else {
                panic!("{cmd}");
            };
            assert!(risky(&json!({ "mode": "fullAccess" })));
            assert!(risky(&json!({ "mode": { "fullAccess": null } })));
            assert!(risky(&json!({})));
            assert!(!risky(&json!({ "mode": "acceptEdits" })));
            assert!(!risky(&json!({ "mode": "auto" })));
        }
    }
}
