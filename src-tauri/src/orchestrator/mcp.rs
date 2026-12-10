//! Per-worker ephemeral MCP configuration built from `crate::extensions::share`.
//! Writes shared MCP entries to a per-job temporary file for one worker process and
//! deletes the file automatically when dropped. Never logs or exposes config values.

use std::path::{Path, PathBuf};

use crate::extensions::model::Tool;
use crate::extensions::roots::Roots;
use crate::extensions::share::{load, worker_mcp_config};

/// RAII guard for a worker's temporary `--mcp-config` JSON file.
pub struct WorkerMcpGuard {
    path: Option<PathBuf>,
    server_count: usize,
}

impl WorkerMcpGuard {
    /// Builds the worker MCP config via `worker_mcp_config(roots, &shares, tool)` and,
    /// when at least one shared MCP server applies, writes it to `runtime_dir`.
    pub fn prepare(
        roots: &Roots,
        shares_path: &Path,
        runtime_dir: &Path,
        task_id: &str,
        target_tool: Option<Tool>,
    ) -> Result<Self, String> {
        let Some(tool) = target_tool else {
            return Ok(Self {
                path: None,
                server_count: 0,
            });
        };

        let shares = load(shares_path);
        let config = worker_mcp_config(roots, &shares, tool);
        let server_count = config
            .get("mcpServers")
            .and_then(|v| v.as_object())
            .map_or(0, |m| m.len());

        if server_count == 0 {
            return Ok(Self {
                path: None,
                server_count: 0,
            });
        }

        std::fs::create_dir_all(runtime_dir)
            .map_err(|e| format!("failed to create worker runtime directory: {e}"))?;
        let file_path = runtime_dir.join(format!("mcp-{task_id}.json"));
        let bytes = serde_json::to_vec(&config)
            .map_err(|e| format!("failed to serialize worker MCP config: {e}"))?;
        std::fs::write(&file_path, bytes)
            .map_err(|e| format!("failed to write worker MCP config: {e}"))?;

        Ok(Self {
            path: Some(file_path),
            server_count,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn server_count(&self) -> usize {
        self.server_count
    }
}

impl Drop for WorkerMcpGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
