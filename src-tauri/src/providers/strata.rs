//! Strata local inference server adapter:
//! - Runs `strata connect claude-code --output json` (read-only, NEVER `--write`)
//! - Extracts worker-only env vars (`ANTHROPIC_BASE_URL`, context/output limits,
//!   `CLAUDE_CODE_SIMPLE=1`) without touching `~/.claude/settings.json` or `~/.codex/config.toml`
//! - Provides an OpenAI-compatible streaming parser & `Provider` (`StrataProvider`)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use super::credentials::MemoryCredentialStore;
use super::http::get_json;
use super::openai::{
    OpenAiApiMode, OpenAiConfig, OpenAiProvider, OpenAiStreamParser, endpoint_url,
};
use super::process::CliCommand;
use super::{Effort, PermissionMode, Provider, RunningTask, TaskRequest, claude_cli};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8080";
pub const SIMPLE_CONTEXT_THRESHOLD: u64 = 32_768;

/// Which CLI harness to query from `strata connect <harness> --output json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrataHarness {
    ClaudeCode,
    Codex,
}

impl StrataHarness {
    pub fn arg(self) -> &'static str {
        match self {
            StrataHarness::ClaudeCode => "claude-code",
            StrataHarness::Codex => "codex",
        }
    }
}

/// Safe UI-facing status of Strata (never includes auth tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataStatus {
    pub installed: bool,
    pub running: bool,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub max_context_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub simple_mode: bool,
    pub error: Option<String>,
}

/// Parsed worker configuration from `strata connect <harness> --output json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrataConnect {
    pub base_url: String,
    pub model: Option<String>,
    pub max_context_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub simple_mode: bool,
    /// Environment variables to attach ONLY to the spawned worker child process.
    pub env: Vec<(String, String)>,
}

impl StrataConnect {
    /// Builds a Harness A Claude Code command plus worker-only Strata env vars.
    pub fn harness_a_command(
        &self,
        claude_program: PathBuf,
        cwd: PathBuf,
        prompt: &str,
        mode: PermissionMode,
        model_override: Option<&str>,
        effort: Option<Effort>,
    ) -> (CliCommand, Vec<(String, String)>) {
        let model = model_override
            .filter(|m| !m.trim().is_empty())
            .or(self.model.as_deref())
            .unwrap_or("strata");
        let cmd = claude_cli::new_command(claude_program, cwd, prompt, mode, model, effort);
        (cmd, self.env.clone())
    }
}

/// Locates `strata.exe` / `strata.cmd` on PATH or under `H:\Strata`.
pub fn find_strata() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    for name in ["strata.exe", "strata.cmd", "strata"] {
        if let Some(hit) = dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()) {
            return Some(hit);
        }
    }
    // Strata Desktop ships its CLI as `control\bin\strata.cmd` (T-037), not as strata.exe.
    [
        PathBuf::from(r"H:\Strata\strata.exe"),
        PathBuf::from(r"H:\Strata\bin\strata.exe"),
        PathBuf::from(r"H:\Strata\strata.cmd"),
        PathBuf::from(r"H:\Strata\control\bin\strata.cmd"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

/// Returns the read-only arguments for `strata connect <harness> --output json`.
/// Never passes `--write`.
pub fn connect_args(harness: StrataHarness) -> [&'static str; 4] {
    ["connect", harness.arg(), "--output", "json"]
}

/// Runs `strata connect <harness> --output json` (read-only, never `--write`). It runs in a
/// Job Object through `process::start`, so its output is drained while it runs (no pipe
/// deadlock on large output) and the whole process tree is killed when `timeout` passes
/// without output.
pub fn read_connect(
    program: &Path,
    harness: StrataHarness,
    timeout: Duration,
) -> Result<StrataConnect, String> {
    use super::ProviderEvent;
    use super::process::{self, Limits, LineParser};
    let cmd = CliCommand {
        program: program.to_path_buf(),
        args: connect_args(harness).iter().map(Into::into).collect(),
        cwd: std::env::temp_dir(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let parser: LineParser = Box::new(|line: &str| {
        vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }]
    });
    let limits = Limits {
        idle: timeout,
        grace: Duration::from_secs(2),
        raw_lines: true,
    };
    let task = process::start(cmd, parser, limits)
        .map_err(|e| format!("Could not run strata connect: {e}"))?;
    // `timeout` bounds the whole run, not only silence: one that keeps trickling output
    // is stopped too.
    let (events, stop) = task.into_parts();
    let deadline = std::time::Instant::now() + timeout;
    let mut stop = Some(stop);
    let mut stdout = String::new();
    let mut outcome: Option<String> = None;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let event = match events.recv_timeout(left) {
            Ok(e) => e,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Some(stop) = stop.take() {
                    stop();
                }
                return Err("Timed out waiting for strata connect.".into());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match event {
            ProviderEvent::TextDelta { text } => {
                stdout.push_str(&text);
                stdout.push('\n');
            }
            ProviderEvent::Failed { error } => outcome = Some(error),
            ProviderEvent::Cancelled => outcome = Some("strata connect was stopped".into()),
            _ => {}
        }
    }
    // The command never prints a hub "result", so a clean exit arrives as exit code 0.
    match outcome {
        Some(e) if process::is_idle_stop(&e, program) => {
            Err("Timed out waiting for strata connect.".into())
        }
        Some(e) if !e.contains("(exit code 0)") => Err(e),
        _ => parse_connect_json(&stdout),
    }
}

/// Parses JSON emitted by `strata connect <harness> --output json`.
pub fn parse_connect_json(raw: &str) -> Result<StrataConnect, String> {
    let v: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("Invalid strata connect JSON: {e}"))?;
    let mut env_map: BTreeMap<String, String> = BTreeMap::new();

    if let Some(obj) = v["env"].as_object() {
        for (k, val) in obj {
            if let Some(s) = value_as_env_string(val) {
                env_map.insert(k.clone(), s);
            }
        }
    }

    let base_url = env_map
        .get("ANTHROPIC_BASE_URL")
        .cloned()
        .or_else(|| env_map.get("OPENAI_BASE_URL").cloned())
        .or_else(|| {
            str_field(
                &v,
                &[
                    "ANTHROPIC_BASE_URL",
                    "OPENAI_BASE_URL",
                    "base_url",
                    "baseUrl",
                ],
            )
        })
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let base_url = base_url.trim_end_matches('/').to_string();

    if !env_map.contains_key("ANTHROPIC_BASE_URL") && !env_map.contains_key("OPENAI_BASE_URL") {
        env_map.insert("ANTHROPIC_BASE_URL".into(), base_url.clone());
    }

    let model = env_map
        .get("ANTHROPIC_MODEL")
        .cloned()
        .or_else(|| str_field(&v, &["ANTHROPIC_MODEL", "model", "served_model"]));

    let max_context_tokens = env_map
        .get("CLAUDE_CODE_MAX_CONTEXT_TOKENS")
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| {
            u64_field(
                &v,
                &[
                    "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
                    "max_context_tokens",
                    "context_tokens",
                    "context_length",
                    "contextLength",
                ],
            )
        });
    if let Some(ctx) = max_context_tokens {
        env_map
            .entry("CLAUDE_CODE_MAX_CONTEXT_TOKENS".into())
            .or_insert_with(|| ctx.to_string());
    }

    let max_output_tokens = env_map
        .get("CLAUDE_CODE_MAX_OUTPUT_TOKENS")
        .or_else(|| env_map.get("MAX_OUTPUT_TOKENS"))
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| {
            u64_field(
                &v,
                &[
                    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
                    "MAX_OUTPUT_TOKENS",
                    "max_output_tokens",
                    "maxOutputTokens",
                ],
            )
        });
    if let Some(out) = max_output_tokens
        && !env_map.contains_key("MAX_OUTPUT_TOKENS")
        && !env_map.contains_key("CLAUDE_CODE_MAX_OUTPUT_TOKENS")
    {
        env_map.insert("MAX_OUTPUT_TOKENS".into(), out.to_string());
    }

    let explicit_simple = env_map
        .get("CLAUDE_CODE_SIMPLE")
        .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
        .or_else(|| v["CLAUDE_CODE_SIMPLE"].as_bool())
        .or_else(|| v["simple"].as_bool())
        .or_else(|| {
            v["CLAUDE_CODE_SIMPLE"]
                .as_str()
                .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
        });

    let simple_mode = explicit_simple
        .unwrap_or_else(|| max_context_tokens.is_some_and(|ctx| ctx <= SIMPLE_CONTEXT_THRESHOLD));
    if simple_mode {
        env_map
            .entry("CLAUDE_CODE_SIMPLE".into())
            .or_insert_with(|| "1".into());
    }

    Ok(StrataConnect {
        base_url,
        model,
        max_context_tokens,
        max_output_tokens,
        simple_mode,
        env: env_map.into_iter().collect(),
    })
}

fn value_as_env_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_string()),
        _ => None,
    }
}

fn str_field(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v[k].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn u64_field(v: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|k| {
        v[k].as_u64()
            .or_else(|| v[k].as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    })
}

/// Checks whether Strata is installed and reachable (using `strata connect --output json`
/// if present, plus an optional local HTTP probe).
pub fn check_status(strata_bin: Option<&Path>, base_url: &str, timeout: Duration) -> StrataStatus {
    let installed = strata_bin.is_some_and(Path::is_file);
    if let Some(bin) = strata_bin.filter(|p| p.is_file()) {
        match read_connect(bin, StrataHarness::ClaudeCode, timeout) {
            Ok(cfg) => {
                let probe = endpoint_url(&cfg.base_url, "/models");
                let running = get_json(&probe, &[], Duration::from_millis(500))
                    .is_ok_and(|(s, _)| (200..=299).contains(&s));
                return StrataStatus {
                    installed: true,
                    running,
                    base_url: Some(cfg.base_url),
                    model: cfg.model,
                    max_context_tokens: cfg.max_context_tokens,
                    max_output_tokens: cfg.max_output_tokens,
                    simple_mode: cfg.simple_mode,
                    error: None,
                };
            }
            Err(err) => {
                let probe = endpoint_url(base_url, "/models");
                let running = get_json(&probe, &[], Duration::from_millis(500))
                    .is_ok_and(|(s, _)| (200..=299).contains(&s));
                return StrataStatus {
                    installed: true,
                    running,
                    base_url: running.then(|| base_url.to_string()),
                    model: None,
                    max_context_tokens: None,
                    max_output_tokens: None,
                    simple_mode: false,
                    error: if running { None } else { Some(err) },
                };
            }
        }
    }

    let probe = endpoint_url(base_url, "/models");
    let running = get_json(&probe, &[], timeout).is_ok_and(|(s, _)| (200..=299).contains(&s));
    StrataStatus {
        installed,
        running,
        base_url: running.then(|| base_url.to_string()),
        model: None,
        max_context_tokens: None,
        max_output_tokens: None,
        simple_mode: false,
        error: None,
    }
}

/// OpenAI-compatible SSE parser used for Strata's `/v1/responses` and `/v1/chat/completions`.
pub type StrataStreamParser = OpenAiStreamParser;

/// Strata Harness B adapter speaking OpenAI-compatible SSE against `base_url`.
pub struct StrataProvider {
    inner: OpenAiProvider,
}

impl StrataProvider {
    pub fn new(base_url: impl Into<String>, api_mode: OpenAiApiMode) -> Self {
        let store = Arc::new(MemoryCredentialStore::new());
        let config = OpenAiConfig {
            base_url: base_url.into(),
            api_mode,
            system: None,
            require_auth: false,
            idle_timeout: Duration::from_secs(30 * 60),
        };
        Self {
            inner: OpenAiProvider::with_config(store, config),
        }
    }
}

impl Default for StrataProvider {
    fn default() -> Self {
        Self::new(format!("{DEFAULT_BASE_URL}/v1"), OpenAiApiMode::Responses)
    }
}

impl Provider for StrataProvider {
    fn name(&self) -> &str {
        "strata"
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        self.inner.start(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderEvent;
    use crate::providers::http::SseFeed;
    use std::net::TcpListener;

    #[test]
    fn large_connect_output_does_not_hang() {
        let dir = tempfile::tempdir().unwrap();
        let pad = "x".repeat(20_000);
        let json = format!(r#"{{"base_url":"http://127.0.0.1:8080","notes":"{pad}"}}"#);
        std::fs::write(dir.path().join("out.json"), json).unwrap();
        // A stand-in `strata.cmd` that prints 20 KB of JSON, well past a pipe buffer.
        let fake = dir.path().join("strata.cmd");
        std::fs::write(&fake, "@type \"%~dp0out.json\"\r\n").unwrap();
        let t0 = std::time::Instant::now();
        let cfg = read_connect(&fake, StrataHarness::ClaudeCode, Duration::from_secs(10)).unwrap();
        assert_eq!(cfg.base_url, "http://127.0.0.1:8080");
        assert!(t0.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn connect_args_never_include_write() {
        let args = connect_args(StrataHarness::ClaudeCode);
        assert_eq!(args, ["connect", "claude-code", "--output", "json"]);
        assert!(!args.contains(&"--write"));
    }

    #[test]
    fn parses_strata_connect_env_and_limits() {
        let json = r#"{
            "env": {
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:8080",
                "ANTHROPIC_MODEL": "strata",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "32768",
                "MAX_OUTPUT_TOKENS": "4096",
                "CLAUDE_CODE_SIMPLE": "1"
            }
        }"#;
        let cfg = parse_connect_json(json).unwrap();
        assert_eq!(cfg.base_url, "http://127.0.0.1:8080");
        assert_eq!(cfg.model.as_deref(), Some("strata"));
        assert_eq!(cfg.max_context_tokens, Some(32_768));
        assert_eq!(cfg.max_output_tokens, Some(4096));
        assert!(cfg.simple_mode);
        assert!(cfg.env.contains(&("CLAUDE_CODE_SIMPLE".into(), "1".into())));
        assert!(
            cfg.env
                .contains(&("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:8080".into()))
        );

        let (cmd, env) = cfg.harness_a_command(
            "claude.exe".into(),
            "C:\\repo".into(),
            "test",
            PermissionMode::AcceptEdits,
            None,
            None,
        );
        assert!(cmd.args.iter().any(|a| a == "strata"));
        assert_eq!(env, cfg.env);
    }

    #[test]
    fn infers_simple_mode_for_small_context_windows() {
        let json = r#"{"base_url":"http://127.0.0.1:8080","max_context_tokens":24576,"max_output_tokens":2048}"#;
        let cfg = parse_connect_json(json).unwrap();
        assert!(cfg.simple_mode);
        assert!(cfg.env.contains(&("CLAUDE_CODE_SIMPLE".into(), "1".into())));
    }

    #[test]
    fn streams_openai_compatible_responses_over_tcp_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let sse_body = "\
data: {\"id\":\"chatcmpl-s1\",\"model\":\"strata\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Strata \"}}]}\n\n\
data: {\"id\":\"chatcmpl-s1\",\"model\":\"strata\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n\
data: [DONE]\n\n";

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req = crate::providers::http::read_test_http_request(&mut stream);
            assert!(req.starts_with("POST /v1/chat/completions "), "{req}");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse_body.len(),
                sse_body
            );
            crate::providers::http::write_test_http_response(&mut stream, resp.as_bytes());
        });

        let provider =
            StrataProvider::new(format!("http://{addr}/v1"), OpenAiApiMode::ChatCompletions);
        let events: Vec<_> = provider
            .start(TaskRequest {
                prompt: "ping".into(),
                model: "strata".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        server.join().unwrap();

        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Done {
                response: "Strata ok".into()
            })
        );

        let mut sse = SseFeed::default();
        let mut parser = StrataStreamParser::new(OpenAiApiMode::ChatCompletions);
        let mut direct = Vec::new();
        for line in sse_body.lines() {
            if let Some((ev, data)) = sse.line(line) {
                direct.extend(parser.feed(&ev, &data));
            }
        }
        assert!(
            matches!(direct.last(), Some(ProviderEvent::Done { response }) if response == "Strata ok")
        );
    }
}
