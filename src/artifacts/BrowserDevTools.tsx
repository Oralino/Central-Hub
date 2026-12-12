// Dev tools for the browser artifact (T-066 merged into T-067): Console, Network and Elements
// for whatever page the browser shows. The page's devtools script (src-tauri/src/browser/
// devtools.js) queues what it sees; `useBrowserDev` drains that queue while the tab is visible
// and `DevToolsDrawer` draws it. The agent's own steps are added to the Console as "agent" lines.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, Icon, TabStrip } from "../ui";
import { api } from "./client";
import type { DevMessage } from "./api";

export interface LogLine {
  n: number;
  level: "log" | "info" | "warn" | "error" | "debug" | "agent";
  text: string;
  source: string;
  at?: string;
}
export interface Request {
  n: number;
  method: string;
  url: string;
  status: number;
  ms: number;
  failed: boolean;
}
export type Picked = Extract<DevMessage, { type: "picked" }>;
export type Tool = "console" | "network" | "elements";

const MAX_ROWS = 500;
const POLL_MS = 700;
const TOOLS_OPEN_KEY = "hub.browser.tools";

/** Drains the page's queue while `live`; `onUserInput` fires when the owner clicks or types in
 * the page (so a running agent can be paused). A new document (`ready`) clears the lists. */
export function useBrowserDev(id: string, live: boolean, onUserInput: () => void) {
  const [logs, setLogs] = useState<LogLine[]>([]);
  const [requests, setRequests] = useState<Request[]>([]);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [picking, setPicking] = useState(false);
  const [tool, setTool] = useState<Tool>("console");
  const [toolsOpen, setToolsOpen] = useState(() => localStorage.getItem(TOOLS_OPEN_KEY) === "1");
  const seq = useRef(0);
  const input = useRef(onUserInput);
  input.current = onUserInput;

  useEffect(() => {
    localStorage.setItem(TOOLS_OPEN_KEY, toolsOpen ? "1" : "0");
  }, [toolsOpen]);

  useEffect(() => {
    if (!live) return;
    let busy = false;
    const tick = async () => {
      if (busy) return;
      busy = true;
      try {
        const msgs = await api.browserDevDrain(id);
        const add: LogLine[] = [];
        const reqs: Request[] = [];
        let fresh = false;
        for (const m of msgs) {
          switch (m.type) {
            case "ready":
              fresh = true;
              add.length = 0;
              reqs.length = 0;
              break;
            case "console":
              add.push({ n: ++seq.current, level: m.level, text: m.text, source: m.source });
              break;
            case "request":
              reqs.push({ n: ++seq.current, ...m });
              break;
            case "picked":
              setPicked(m);
              setTool("elements");
              setToolsOpen(true);
              break;
            case "pick-ended":
              setPicking(false);
              break;
            case "user-input":
              input.current();
              break;
          }
        }
        if (fresh) {
          setLogs(add);
          setRequests(reqs);
        } else {
          if (add.length) setLogs((l) => [...l, ...add].slice(-MAX_ROWS));
          if (reqs.length) setRequests((r) => [...r, ...reqs].slice(-MAX_ROWS));
        }
      } catch {
        /* the page is loading or busy: try again next tick */
      } finally {
        busy = false;
      }
    };
    const t = setInterval(() => void tick(), POLL_MS);
    return () => clearInterval(t);
  }, [id, live]);

  const addAgentLine = useCallback((text: string) => {
    const at = new Date().toLocaleTimeString([], { hour12: false });
    setLogs((l) => [...l, { n: ++seq.current, level: "agent" as const, text, source: "", at }].slice(-MAX_ROWS));
  }, []);

  const togglePick = () => {
    const next = !picking;
    setPicking(next);
    void api.browserDevCmd(id, next ? "pick" : "unpick").catch(() => setPicking(false));
  };
  const stopPick = useCallback(() => {
    setPicking(false);
    void api.browserDevCmd(id, "unpick").catch(() => {});
  }, [id]);

  const problems = useMemo(() => logs.filter((l) => l.level === "error"), [logs]);

  return {
    logs,
    requests,
    picked,
    picking,
    tool,
    setTool,
    toolsOpen,
    setToolsOpen,
    problems,
    addAgentLine,
    togglePick,
    stopPick,
    clear: () => (tool === "console" ? setLogs([]) : setRequests([])),
  };
}

export type BrowserDev = ReturnType<typeof useBrowserDev>;

export function DevToolsDrawer({
  dev,
  onAskToFix,
  onMention,
}: {
  dev: BrowserDev;
  onAskToFix: () => void;
  onMention: () => void;
}) {
  const { logs, requests, picked, tool, toolsOpen, problems } = dev;
  return (
    <div className={`flex shrink-0 flex-col border-t border-line ${toolsOpen ? "h-56" : ""}`}>
      <div className="flex h-9 shrink-0 items-stretch">
        <TabStrip
          aria-label="Developer tools"
          tabs={[
            {
              id: "console",
              label: "Console",
              icon: "terminal",
              meta: problems.length ? String(problems.length) : undefined,
            },
            {
              id: "network",
              label: "Network",
              icon: "globe",
              meta: requests.length ? String(requests.length) : undefined,
            },
            { id: "elements", label: "Elements", icon: "pointer" },
          ]}
          activeId={toolsOpen ? tool : null}
          onSelect={(id) => {
            dev.setTool(id as Tool);
            dev.setToolsOpen(true);
          }}
        />
        <span className="ml-auto flex items-center gap-1.5 pr-2">
          {tool === "console" && problems.length > 0 && (
            <Button size="sm" icon="sparkle" onClick={onAskToFix}>
              Ask the agent to fix {problems.length} error{problems.length === 1 ? "" : "s"}
            </Button>
          )}
          {tool !== "elements" && (logs.length > 0 || requests.length > 0) && (
            <Button size="sm" variant="ghost" icon="trash" iconOnly aria-label="Clear" onClick={dev.clear} />
          )}
          <Button
            size="sm"
            variant="ghost"
            icon={toolsOpen ? "chev-d" : "chev-r"}
            iconOnly
            aria-label={toolsOpen ? "Hide developer tools" : "Show developer tools"}
            onClick={() => dev.setToolsOpen((o) => !o)}
          />
        </span>
      </div>
      {toolsOpen && (
        <div className="min-h-0 flex-1 overflow-auto font-mono text-[12px]" role="log" aria-label={tool}>
          {tool === "console" &&
            (logs.length ? (
              logs.map((l) => (
                <div
                  key={l.n}
                  className={`flex gap-4 border-b border-line px-3 py-1.5 ${
                    l.level === "error"
                      ? "bg-danger-tint text-danger"
                      : l.level === "warn"
                        ? "bg-warning-tint text-warning"
                        : l.level === "agent"
                          ? "text-accent"
                          : "text-text-secondary"
                  }`}
                >
                  <span className="w-10 shrink-0">{l.level === "info" || l.level === "debug" ? "log" : l.level}</span>
                  <span className="min-w-0 flex-1 break-words whitespace-pre-wrap">{l.text}</span>
                  {l.source && <span className="shrink-0 text-text-muted underline">{l.source}</span>}
                  {l.at && <span className="shrink-0 text-text-muted">{l.at}</span>}
                </div>
              ))
            ) : (
              <p className="px-3 py-3 text-text-muted">No console messages yet.</p>
            ))}
          {tool === "network" &&
            (requests.length ? (
              requests.map((r) => (
                <div
                  key={r.n}
                  className={`flex gap-4 border-b border-line px-3 py-1.5 ${r.failed ? "text-danger" : "text-text-secondary"}`}
                >
                  <span className="w-12 shrink-0">{r.method}</span>
                  <span className="min-w-0 flex-1 truncate" title={r.url}>
                    {r.url}
                  </span>
                  <span className="w-10 shrink-0 text-right">{r.status || "—"}</span>
                  <span className="w-14 shrink-0 text-right text-text-muted">{r.ms} ms</span>
                </div>
              ))
            ) : (
              <p className="px-3 py-3 text-text-muted">Requests the page makes with fetch or XHR show here.</p>
            ))}
          {tool === "elements" &&
            (picked ? (
              <div className="flex flex-col gap-3 px-3 py-3">
                <div className="flex items-center gap-2">
                  <Badge tone="accent" mono>
                    {picked.label}
                  </Badge>
                  <span className="text-text-muted">
                    {picked.width} × {picked.height}
                  </span>
                  <span className="ml-auto">
                    <Button size="sm" icon="comment" onClick={onMention}>
                      Mention in chat
                    </Button>
                  </span>
                </div>
                <div className="text-text-muted">{picked.selector}</div>
                <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
                  {Object.entries(picked.styles).map(([k, v]) => (
                    <div key={k} className="contents">
                      <dt className="text-text-muted">{k}</dt>
                      <dd className="truncate text-text-secondary">{v}</dd>
                    </div>
                  ))}
                </dl>
                <pre className="overflow-auto rounded-md border border-line bg-surface-sunk p-2 whitespace-pre-wrap text-text-secondary">
                  {picked.html}
                </pre>
              </div>
            ) : (
              <p className="flex items-center gap-2 px-3 py-3 text-text-muted">
                <Icon name="pointer" size={13} /> Pick an element in the page to see its size, styles and HTML.
              </p>
            ))}
        </div>
      )}
    </div>
  );
}
