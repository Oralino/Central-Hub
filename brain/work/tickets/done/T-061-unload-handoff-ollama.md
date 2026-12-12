# T-061: Unload the background handoff Ollama model after it finishes

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
When the background handoff summary writer loads a local Ollama model (e.g. `qwen38-27b-64k`), it stayed resident in VRAM/RAM for Ollama's default 5-minute keep-alive window after finishing the summary. Unload it right after the summary finishes when the writer was the one that loaded it.

## Decision
Before starting the local writer in `run_local_writer`, check `ollama::is_loaded` for the chosen model. If it was not already loaded, construct `OllamaWriterGuard::new_and_unload`; when the guard drops (on success, error, timeout, or panic), clear `state.ollama_model`, check `system::ollama_models_in_use(&app)` so a chat or build job that started using the model mid-summary isn't disrupted, and otherwise call `ollama::set_loaded(..., false)` (`keep_alive: 0`) to unload immediately. If the model was already loaded beforehand, leave it loaded.

## Changes
- `src-tauri/src/chats/handoff.rs`
- `src-tauri/src/system.rs`
- Branch: `fix/T-061-unload-handoff-ollama`, PR #42
- Commit: `5dfda3b` fix: unload local handoff Ollama model after summary finishes (T-061)

## Verification
- Unit tests in `src-tauri/src/chats/handoff.rs` (`writer_unloads_only_when_it_loaded_model_and_nothing_uses_it`).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --lib chats::handoff`.
