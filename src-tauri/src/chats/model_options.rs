//! The model menu's options that reach a run (T-089): Fast mode for Claude Code, and the
//! context window and idle memory time for Ollama. The page sends them whenever they change
//! and once at start; runs read them when they begin.

use std::time::Duration;

use tauri::{AppHandle, State};

use super::runs::ChatRuns;
use crate::providers::{claude_cli, ollama};

/// Smallest and largest context window (tokens) the menu may send. Ollama refuses a window the
/// model cannot hold on its own; this only keeps a typo from reaching it.
const MIN_CTX: u64 = 2_048;
const MAX_CTX: u64 = 4_194_304;
/// The idle times the menu offers; "-1" is Never. Anything else is refused.
const KEEP_ALIVE: [&str; 4] = ["5m", "30m", "1h", "-1"];

fn check_keep_alive(value: &str) -> Result<(), String> {
    KEEP_ALIVE
        .contains(&value)
        .then_some(())
        .ok_or_else(|| "Pick 5 min, 30 min, 1 hour or Never.".to_string())
}

/// Checks the values the page sent. Pure: nothing is stored.
fn validate(num_ctx: Option<u64>, keep_alive: Option<&str>) -> Result<(), String> {
    if let Some(n) = num_ctx
        && !(MIN_CTX..=MAX_CTX).contains(&n)
    {
        return Err(format!(
            "The context window must be between {MIN_CTX} and {MAX_CTX} tokens."
        ));
    }
    if let Some(k) = keep_alive {
        check_keep_alive(k)?;
    }
    Ok(())
}

/// Validates and stores the options. `None` leaves a value to the model's and the server's own
/// default ("Model default" in the menu).
pub fn apply(fast: bool, num_ctx: Option<u64>, keep_alive: Option<String>) -> Result<(), String> {
    validate(num_ctx, keep_alive.as_deref())?;
    claude_cli::set_fast_mode(fast);
    ollama::set_run_options(num_ctx, keep_alive);
    Ok(())
}

/// Tauri command: stores Fast mode and the Ollama options for the runs that start next.
#[tauri::command]
pub fn set_model_options(
    fast: bool,
    num_ctx: Option<u64>,
    keep_alive: Option<String>,
) -> Result<(), String> {
    apply(fast, num_ctx, keep_alive)
}

/// Tauri command: after a reply on an Ollama model, sets how long it stays in memory. Does
/// nothing (returns false) while any hub run, job or handoff writer uses that model, or when
/// the model is not loaded. Used for chats that run Claude Code on Ollama, where the request
/// cannot carry `keep_alive`.
#[tauri::command(async)]
pub fn ollama_apply_keep_alive(
    app: AppHandle,
    _runs: State<'_, ChatRuns>,
    model: String,
    keep_alive: String,
) -> Result<bool, String> {
    check_keep_alive(&keep_alive)?;
    if !super::runs::valid_model(&model) {
        return Err("This model name isn't one the hub can send to Ollama.".into());
    }
    if crate::system::ollama_models_in_use(&app)
        .iter()
        .any(|u| ollama::same_model(&model, u))
    {
        return Ok(false);
    }
    let base = ollama::DEFAULT_BASE_URL;
    if !ollama::is_loaded(base, &model, Duration::from_millis(800)).unwrap_or(false) {
        return Ok(false);
    }
    ollama::set_keep_alive(base, &model, &keep_alive, Duration::from_secs(10))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_values_the_menu_never_offers() {
        // Only `validate`: `apply` writes process-wide settings that other tests read.
        assert!(validate(Some(100), None).is_err());
        assert!(validate(Some(MAX_CTX + 1), None).is_err());
        assert!(validate(None, Some("2d")).is_err());
        assert!(validate(Some(65_536), Some("30m")).is_ok());
        assert!(validate(None, None).is_ok());
        assert!(validate(None, Some("-1")).is_ok());
    }
}
