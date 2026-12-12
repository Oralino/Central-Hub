// Terminal artifact (T-064): run a command in the project's folder and watch its output.
// Each command runs on its own (PowerShell on Windows) in a Job Object, so Stop ends the
// whole process tree; closing the tab stops anything still running. Commands the agent ran
// in this folder show here too, with Run again.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Badge, Button, Icon, Spinner, inputClass } from "../ui";
import { api } from "./client";
import { SubHeader, useArtifactExport } from "./parts";
import { agentCommands, baseName, subscribeAgentCommands, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { TerminalEvent } from "./api";

type TerminalSpec = Extract<ArtifactSpec, { kind: "terminal" }>;

interface Run {
  key: number;
  runId: string | null;
  command: string;
  startedAt: number;
  lines: string[];
  /** Lines dropped from the top once a run passes the cap. */
  dropped: number;
  state: "starting" | "running" | "exit" | "failed" | "stopped";
  code?: number;
  error?: string;
}

const MAX_LINES = 5000;
// eslint-disable-next-line no-control-regex
const ANSI = /\u001b\[[0-9;?]*[ -/]*[@-~]/g;

// Output arrives on one app-wide event; events for a run id not yet known are kept until
// the run's start call returns it.
const early = new Map<string, TerminalEvent[]>();
const routes = new Map<string, (e: TerminalEvent) => void>();
let listening = false;
/** Stops a run nobody shows any more and drops what is left of its output. */
function abandon(runId: string) {
  early.delete(runId);
  routes.set(runId, (e) => {
    if (e.kind !== "line") routes.delete(runId);
  });
  void api.terminalStop(runId);
}

function listenOnce() {
  if (listening) return;
  listening = true;
  void api.onTerminal((e) => {
    const route = routes.get(e.runId);
    if (route) route(e);
    else early.set(e.runId, [...(early.get(e.runId) ?? []), e]);
  });
}

export default function TerminalArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as TerminalSpec;
  const [runs, setRuns] = useState<Run[]>([]);
  const [input, setInput] = useState("");
  const [historyAt, setHistoryAt] = useState<number | null>(null);
  const seq = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const stick = useRef(true);
  const agent = useSyncExternalStore(subscribeAgentCommands, () => agentCommands(spec.root));
  const runsRef = useRef(runs);
  runsRef.current = runs;
  const alive = useRef(true);

  listenOnce();

  const apply = useCallback((key: number, e: TerminalEvent) => {
    setRuns((rs) =>
      rs.map((r) => {
        if (r.key !== key) return r;
        switch (e.kind) {
          case "line": {
            const lines = [...r.lines, e.text.replace(ANSI, "")];
            const over = Math.max(0, lines.length - MAX_LINES);
            return { ...r, state: "running", lines: over ? lines.slice(over) : lines, dropped: r.dropped + over };
          }
          case "exit":
            return { ...r, state: "exit", code: e.code };
          case "failed":
            return { ...r, state: "failed", error: e.error };
          case "stopped":
            return { ...r, state: "stopped" };
        }
      }),
    );
  }, []);

  const run = useCallback(
    async (command: string) => {
      const cmd = command.trim();
      if (!cmd) return;
      const key = ++seq.current;
      stick.current = true;
      setRuns((rs) => [
        ...rs,
        { key, runId: null, command: cmd, startedAt: Date.now(), lines: [], dropped: 0, state: "starting" },
      ]);
      try {
        const runId = await api.terminalRun(spec.root, cmd);
        // The tab closed while the command was starting: stop it rather than leave it unseen.
        if (!alive.current) return abandon(runId);
        routes.set(runId, (e) => {
          apply(key, e);
          if (e.kind !== "line") routes.delete(runId);
        });
        setRuns((rs) =>
          rs.map((r) => (r.key === key ? { ...r, runId, state: r.state === "starting" ? "running" : r.state } : r)),
        );
        const route = routes.get(runId);
        for (const e of early.get(runId) ?? []) route?.(e);
        early.delete(runId);
      } catch (e) {
        setRuns((rs) => rs.map((r) => (r.key === key ? { ...r, state: "failed", error: String(e) } : r)));
      }
    },
    [spec.root, apply],
  );

  // A terminal opened with a command (Run again on an agent's command) runs it at once.
  const ranInitial = useRef(false);
  useEffect(() => {
    if (spec.command && !ranInitial.current) {
      ranInitial.current = true;
      void run(spec.command);
    }
  }, [spec.command, run]);

  // Closing the tab stops what is still running.
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      for (const r of runsRef.current)
        if (r.runId && (r.state === "running" || r.state === "starting")) abandon(r.runId);
    };
  }, []);

  useEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [runs]);

  useEffect(() => {
    if (active) inputRef.current?.focus();
  }, [active]);

  useArtifactExport(artifact.id, {
    text: () => runs.map((r) => [`> ${r.command}`, ...r.lines].join("\n")).join("\n\n"),
    fileName: "terminal.log",
    openFolder: true,
  });

  const history = runs.map((r) => r.command);
  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      void run(input);
      setInput("");
      setHistoryAt(null);
    } else if (e.key === "ArrowUp" && history.length) {
      e.preventDefault();
      const at = historyAt === null ? history.length - 1 : Math.max(0, historyAt - 1);
      setHistoryAt(at);
      setInput(history[at]);
    } else if (e.key === "ArrowDown" && historyAt !== null) {
      e.preventDefault();
      const at = historyAt + 1;
      if (at >= history.length) {
        setHistoryAt(null);
        setInput("");
      } else {
        setHistoryAt(at);
        setInput(history[at]);
      }
    }
  };

  const running = runs.filter((r) => r.state === "running" || r.state === "starting");

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {running.length > 0 && (
              <Badge tone="accent" dot="running">
                {running.length} running
              </Badge>
            )}
            <Button
              variant="ghost"
              size="sm"
              icon="trash"
              disabled={!runs.length || running.length > 0}
              onClick={() => setRuns([])}
            >
              Clear
            </Button>
          </>
        }
      >
        <Icon name="terminal" size={13} className="text-text-tertiary" />
        <span className="truncate font-mono text-text-secondary" title={spec.root}>
          {spec.root}
        </span>
      </SubHeader>
      <div
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
        className="min-h-0 flex-1 overflow-auto bg-surface-sunk px-4 py-3 font-mono text-[12px] leading-[20px]"
        aria-live="polite"
      >
        {agent.length > 0 && (
          <section aria-label="Commands the agent ran" className="mb-4 flex flex-col gap-1">
            <span className="text-label text-text-muted">The agent ran</span>
            {agent.slice(-8).map((c, i) => (
              <div key={i} className="flex items-center gap-2 text-text-tertiary">
                <span className="text-text-muted">›</span>
                <span className="min-w-0 flex-1 truncate">{c.command}</span>
                <Button size="sm" variant="ghost" icon="refresh" onClick={() => void run(c.command)}>
                  Run again
                </Button>
              </div>
            ))}
          </section>
        )}
        {!runs.length && (
          <p className="font-sans text-[12px] text-text-muted">
            Commands run in {baseName(spec.root)} with PowerShell. Each one runs on its own, so cd doesn't carry to the
            next.
          </p>
        )}
        {runs.map((r) => (
          <section key={r.key} aria-label={r.command} className="mb-4">
            <div className="flex items-center gap-2">
              <span className="text-text-muted">PS {baseName(spec.root)}&gt;</span>
              <span className="min-w-0 flex-1 truncate text-text">{r.command}</span>
              {(r.state === "running" || r.state === "starting") && (
                <>
                  <Spinner />
                  <Button
                    size="sm"
                    variant="ghost"
                    icon="stop"
                    disabled={!r.runId}
                    onClick={() => r.runId && void api.terminalStop(r.runId)}
                  >
                    Stop
                  </Button>
                </>
              )}
              {r.state === "exit" && (
                <Badge tone={r.code === 0 ? "success" : "danger"} icon={r.code === 0 ? "check" : "alert"} mono>
                  exit {r.code}
                </Badge>
              )}
              {r.state === "stopped" && <Badge icon="stop">Stopped</Badge>}
              {r.state !== "running" && r.state !== "starting" && (
                <Button
                  size="sm"
                  variant="ghost"
                  icon="refresh"
                  iconOnly
                  aria-label={`Run ${r.command} again`}
                  onClick={() => void run(r.command)}
                />
              )}
            </div>
            {r.dropped > 0 && <div className="text-text-muted">… {r.dropped} earlier lines not kept</div>}
            {r.lines.map((l, i) => (
              <div key={i} className="break-all whitespace-pre-wrap text-text-secondary">
                {l || " "}
              </div>
            ))}
            {r.state === "failed" && <div className="font-sans text-danger">{r.error}</div>}
          </section>
        ))}
      </div>
      <div className="flex h-12 shrink-0 items-center gap-2 border-t border-line bg-surface-card px-3">
        <span className="font-mono text-[12px] text-text-muted">PS&gt;</span>
        <input
          ref={inputRef}
          className={`${inputClass({ mono: true, size: "sm" })} flex-1`}
          placeholder="Type a command and press Enter"
          aria-label="Command"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={onKey}
          spellCheck={false}
        />
        <Button size="sm" icon="play" disabled={!input.trim()} onClick={() => (void run(input), setInput(""))}>
          Run
        </Button>
      </div>
    </div>
  );
}
