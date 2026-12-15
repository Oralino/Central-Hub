// Settings > Tools: inspect installed CLIs and install or locate their executables.
// Installer output is announced as it arrives so setup remains keyboard and screen reader friendly.
import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./client";
import { errorText, type ToolId, type ToolInstallEvent, type ToolSetupStatus } from "./api";
import { Badge, Button, Callout, ConfirmDialog, SectionHeader } from "../ui";

const TOOL_LABELS: Record<ToolId, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
  antigravity: "Antigravity",
  ollama: "Ollama",
  strata: "Strata",
};

export function ToolsSection() {
  const [tools, setTools] = useState<ToolSetupStatus[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<ToolSetupStatus | null>(null);
  // Each line gets a running id so list keys stay stable once old lines are dropped.
  const [logs, setLogs] = useState<Partial<Record<ToolId, { id: number; text: string }[]>>>({});
  const lineId = useRef(0);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setTools(await api.toolSetupStatuses());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;
    const receive = (event: ToolInstallEvent) => {
      if (!active) return;
      if (event.line)
        setLogs((current) => ({
          ...current,
          [event.id]: [...(current[event.id] ?? []), { id: lineId.current++, text: event.line! }].slice(-200),
        }));
      if (event.done) {
        if (event.ok) setSuccess(`${TOOL_LABELS[event.id]} installed.`);
        else if (event.error) setError(event.error);
        // Any end (success, failure, cancel) clears the row's "installing" state from the backend.
        void refresh();
      }
    };
    if ("__TAURI_INTERNALS__" in window) {
      void listen<ToolInstallEvent>("tool-install", (event) => receive(event.payload))
        .then((dispose) => {
          if (active) unlisten = dispose;
          else dispose();
        })
        .catch((e: unknown) => setError(errorText(e)));
    } else {
      const handler = (event: Event) => receive((event as CustomEvent<ToolInstallEvent>).detail);
      window.addEventListener("tool-install", handler);
      unlisten = () => window.removeEventListener("tool-install", handler);
    }
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refresh]);

  const install = async (tool: ToolSetupStatus) => {
    setError(null);
    setSuccess(null);
    setLogs((current) => ({ ...current, [tool.id]: [] }));
    try {
      await api.toolInstall(tool.id);
      if (tool.install?.kind === "url") setSuccess("Download page opened. After installing, click Rescan.");
      // The backend reports `installing` itself; a local flag could outlive a `done` that already arrived.
      else void refresh();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const locate = async (id: ToolId) => {
    setError(null);
    try {
      let path: string | null = null;
      if ("__TAURI_INTERNALS__" in window) {
        const { open } = await import("@tauri-apps/plugin-dialog");
        const selected = await open({
          multiple: false,
          directory: false,
          filters: [{ name: "Programs", extensions: ["exe", "cmd"] }],
        });
        path = typeof selected === "string" ? selected : null;
      } else {
        const input = document.createElement("input");
        input.type = "file";
        input.accept = ".exe,.cmd";
        path = await new Promise((resolve) => {
          input.addEventListener("change", () => resolve(input.files?.[0]?.name ?? null));
          input.addEventListener("cancel", () => resolve(null));
          input.click();
        });
      }
      if (path) {
        await api.toolSetPath(id, path);
        await refresh();
        setSuccess("Tool path saved.");
      }
    } catch (e) {
      setError(errorText(e));
    }
  };

  const clearPath = async (id: ToolId) => {
    try {
      await api.toolClearPath(id);
      await refresh();
      setSuccess("Auto-detected path restored.");
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <SectionHeader title="Tools" />
          <p className="mt-1.5 text-[11px] text-text-muted">
            Install command line tools or choose an existing executable.
          </p>
        </div>
        <Button
          size="sm"
          icon="refresh"
          busy={loading}
          onClick={() => {
            setSuccess(null);
            void refresh();
          }}
        >
          Rescan
        </Button>
      </div>
      {error && <Callout tone="warning">{error}</Callout>}
      {success && <Callout tone="success">{success}</Callout>}
      <div className="space-y-2.5">
        {tools.map((tool) => (
          <div key={tool.id} className="space-y-2 rounded-lg border border-line bg-surface-card p-3.5">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0 space-y-1">
                <div className="flex flex-wrap items-center gap-2">
                  <h3 className="text-[13px] font-medium text-text">{tool.label}</h3>
                  <Badge
                    tone={tool.installing ? "accent" : tool.installed ? "success" : "neutral"}
                    icon={tool.installing ? "bolt" : tool.installed ? "check" : "alert"}
                  >
                    {tool.installing ? "Installing…" : tool.installed ? "Installed" : "Not found"}
                  </Badge>
                  {tool.source === "custom" && <Badge>Custom</Badge>}
                </div>
                <div className="font-mono text-[11px] break-all text-text-muted">
                  {tool.version ? `Version ${tool.version}` : "Version unknown"}
                  {tool.path ? ` · ${tool.path}` : " · No path set"}
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {!tool.installed && tool.install && (
                  <Button
                    size="sm"
                    icon="download"
                    aria-label={`${tool.install.kind === "url" ? "Get download page for" : "Install"} ${tool.label}`}
                    disabled={tool.installing}
                    onClick={() => (tool.install?.kind === "command" ? setConfirm(tool) : void install(tool))}
                  >
                    {tool.install.kind === "url" ? "Get download page" : "Install…"}
                  </Button>
                )}
                <Button size="sm" aria-label={`Locate ${tool.label}`} onClick={() => void locate(tool.id)}>
                  Locate…
                </Button>
                {tool.source === "custom" && (
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Use auto-detect for ${tool.label}`}
                    onClick={() => void clearPath(tool.id)}
                  >
                    Use auto-detect
                  </Button>
                )}
              </div>
            </div>
            {tool.id === "strata" && (
              <p className="text-[11px] text-text-muted">
                Strata has no public installer; point the app at strata.exe or strata.cmd.
              </p>
            )}
            {tool.id === "ollama" && (
              <p className="text-[11px] text-text-muted">
                The hub talks to Ollama over its local server, so a located file only changes what is shown here.
              </p>
            )}
            {(tool.installing || logs[tool.id] !== undefined) && (
              // One live region per tool, mounted as soon as an install is requested and kept after it
              // ends, with one child per line so a screen reader announces only the new line.
              <div
                role="log"
                tabIndex={0}
                // Keep the newest line in view as output arrives.
                ref={(el) => {
                  if (el) el.scrollTop = el.scrollHeight;
                }}
                aria-label={`${tool.label} installer output`}
                className="max-h-40 overflow-auto rounded-md border border-line bg-surface-sunk p-2 font-mono text-[11px] whitespace-pre-wrap text-text-secondary"
              >
                {(logs[tool.id] ?? []).length === 0 ? (
                  <div>{tool.installing ? "Waiting for installer output…" : "The installer printed nothing."}</div>
                ) : (
                  (logs[tool.id] ?? []).map((line) => <div key={line.id}>{line.text}</div>)
                )}
              </div>
            )}
            {tool.installing && (
              <Button
                size="sm"
                variant="danger"
                aria-label={`Cancel ${tool.label} install`}
                onClick={async () => {
                  try {
                    await api.toolInstallCancel(tool.id);
                  } catch (e) {
                    setError(errorText(e));
                  }
                }}
              >
                Cancel install
              </Button>
            )}
          </div>
        ))}
      </div>
      <ConfirmDialog
        open={confirm !== null}
        title={`Install ${confirm?.label ?? "tool"}?`}
        confirmLabel="Install tool"
        cancelLabel="Cancel"
        onCancel={() => setConfirm(null)}
        onConfirm={() => {
          const selected = confirm;
          setConfirm(null);
          if (selected) void install(selected);
        }}
      >
        <p>This runs the official installer command:</p>
        <pre className="mt-2 overflow-auto rounded-md border border-line bg-surface-sunk p-2 font-mono text-[12px] break-all whitespace-pre-wrap text-text">
          {confirm?.install?.kind === "command" ? confirm.install.display : ""}
        </pre>
        <p className="mt-2">This downloads and runs the official installer.</p>
      </ConfirmDialog>
    </section>
  );
}
