// Browser preview artifact (T-066): a dev server on this PC (`npm run dev`) shown through the
// hub's loopback proxy, which adds a script that reports console messages, errors, requests and
// a picked element (src-tauri/src/artifacts/preview.rs, preview_inject.js). Device sizes scale
// the page to fit; console errors can go to the agent in one click. The page runs on the
// proxy's own origin, so it can't reach the hub.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Badge, Button, EmptyState, Icon, Spinner, TabStrip, inputClass, useToast } from "../ui";
import { api } from "./client";
import { SubHeader, useArtifactExport } from "./parts";
import { closeArtifact, openArtifact, previewHost, sendToAgent, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { PreviewTarget } from "./api";

type PreviewSpec = Extract<ArtifactSpec, { kind: "preview" }>;

type Device = "desktop" | "tablet" | "phone";
const DEVICES: Record<Device, { label: string; icon: "monitor" | "tablet" | "phone"; size: [number, number] | null }> =
  {
    desktop: { label: "Desktop", icon: "monitor", size: null },
    tablet: { label: "Tablet", icon: "tablet", size: [820, 1180] },
    phone: { label: "Phone", icon: "phone", size: [390, 844] },
  };

interface LogLine {
  n: number;
  level: "log" | "info" | "warn" | "error" | "debug";
  text: string;
  source: string;
}
interface Request {
  n: number;
  method: string;
  url: string;
  status: number;
  ms: number;
  failed: boolean;
}
interface Picked {
  label: string;
  selector: string;
  width: number;
  height: number;
  text: string;
  html: string;
  styles: Record<string, string>;
}

const MAX_ROWS = 500;
const TOOLS_OPEN_KEY = "hub.preview.tools";

export default function PreviewArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as PreviewSpec;
  const toast = useToast();
  const frame = useRef<HTMLIFrameElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const [target, setTarget] = useState<PreviewTarget | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [found, setFound] = useState<string[] | null>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [path, setPath] = useState("/");
  const [address, setAddress] = useState("");
  const [connected, setConnected] = useState(false);
  const [device, setDevice] = useState<Device>("desktop");
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [picking, setPicking] = useState(false);
  const [logs, setLogs] = useState<LogLine[]>([]);
  const [requests, setRequests] = useState<Request[]>([]);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [tool, setTool] = useState<"console" | "network" | "elements">("console");
  const [toolsOpen, setToolsOpen] = useState(() => localStorage.getItem(TOOLS_OPEN_KEY) !== "0");
  const seq = useRef(0);

  // Open the proxy for the dev server (or list the ones running when no URL was given).
  useEffect(() => {
    let alive = true;
    setError(null);
    if (!spec.url) {
      api
        .previewPorts()
        .then((p) => alive && setFound(p))
        .catch((e) => alive && setError(String(e)));
      return () => {
        alive = false;
      };
    }
    api
      .previewOpen(spec.url)
      .then((t) => {
        if (!alive) return;
        setTarget(t);
        setPath(t.path || "/");
        setAddress(t.path || "/");
        setSrc(t.proxy + t.path);
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [spec.url]);

  const post = useCallback((cmd: string) => {
    frame.current?.contentWindow?.postMessage({ __hubCmd: cmd }, "*");
  }, []);

  // Messages from the page's reporting script.
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (!frame.current || e.source !== frame.current.contentWindow) return;
      const d = e.data as { __hubPreview?: number; type?: string } & Record<string, unknown>;
      if (!d || d.__hubPreview !== 1) return;
      switch (d.type) {
        case "ready":
          setConnected(true);
          break;
        case "location": {
          // A page that isn't served over http (the dev mock's blob page) has no usable path.
          const raw = String(d.path || "/");
          const hash = raw.includes("#") ? raw.slice(raw.indexOf("#")) : "";
          const p = raw.startsWith("/") ? raw : `/${hash}`;
          setPath(p);
          setAddress(p);
          break;
        }
        case "console":
          setLogs((l) =>
            [
              ...l,
              {
                n: ++seq.current,
                level: d.level as LogLine["level"],
                text: String(d.text),
                source: String(d.source ?? ""),
              },
            ].slice(-MAX_ROWS),
          );
          break;
        case "request":
          setRequests((r) =>
            [
              ...r,
              {
                n: ++seq.current,
                method: String(d.method),
                url: String(d.url),
                status: Number(d.status),
                ms: Number(d.ms),
                failed: !!d.failed,
              },
            ].slice(-MAX_ROWS),
          );
          break;
        case "picked":
          setPicked(d as unknown as Picked);
          setTool("elements");
          setToolsOpen(true);
          break;
        case "pick-ended":
          setPicking(false);
          break;
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, []);

  // Fit the chosen device size into the stage.
  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [src]);
  const dev = DEVICES[device].size;
  const pad = 24;
  const frameW = dev ? dev[0] : box.w;
  const frameH = dev ? dev[1] : box.h;
  const scale = dev ? Math.min(1, (box.w - pad) / dev[0], (box.h - pad) / dev[1]) : 1;

  useEffect(() => {
    localStorage.setItem(TOOLS_OPEN_KEY, toolsOpen ? "1" : "0");
  }, [toolsOpen]);

  const reload = () => {
    setConnected(false);
    post("reload");
    // A page that never loaded has no script to reload it.
    if (!connected && target && frame.current) frame.current.src = target.proxy + path;
  };

  const go = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter" || !target) return;
    const v = address.trim();
    if (/^(https?:\/\/|localhost|127\.|\[::1\]|:\d)/i.test(v) && previewHost(v) !== previewHost(target.target)) {
      openArtifact({ kind: "preview", root: spec.root, url: v });
      return;
    }
    const p = v.replace(/^https?:\/\/[^/]+/i, "") || "/";
    setConnected(false);
    setSrc(target.proxy + (p.startsWith("/") ? p : `/${p}`));
  };

  const togglePick = () => {
    const next = !picking;
    setPicking(next);
    post(next ? "pick" : "unpick");
  };

  const problems = useMemo(() => logs.filter((l) => l.level === "error"), [logs]);

  const askToFix = () => {
    const where = target ? `${target.target}${path}` : spec.url;
    const lines = problems.slice(-12).map((l) => `- ${l.text}${l.source ? ` (${l.source})` : ""}`);
    const text = `The preview at ${where} shows ${problems.length} console error${problems.length === 1 ? "" : "s"}. Please fix ${problems.length === 1 ? "it" : "them"}:\n${lines.join("\n")}`;
    if (sendToAgent(text)) toast.show({ tone: "success", message: "Added to the chat's message" });
    else
      void navigator.clipboard
        .writeText(text)
        .then(() => toast.show({ tone: "info", message: "No chat is open here, so the errors were copied." }));
  };

  const mentionElement = () => {
    if (!picked) return;
    const where = target ? `${target.target}${path}` : spec.url;
    const text = `In the preview at ${where}, about the element \`${picked.selector}\` (${picked.label}, ${picked.width} × ${picked.height}):\n\n`;
    if (sendToAgent(text)) toast.show({ tone: "success", message: "Added to the chat's message" });
    else void navigator.clipboard.writeText(text + picked.html);
  };

  useArtifactExport(artifact.id, {
    text: () => logs.map((l) => `${l.level}\t${l.text}${l.source ? `\t${l.source}` : ""}`).join("\n"),
    fileName: "console.log",
    openFolder: true,
  });

  useEffect(() => {
    if (!active && picking) {
      setPicking(false);
      post("unpick");
    }
  }, [active, picking, post]);

  if (error)
    return (
      <EmptyState icon="globe" title="The preview couldn't open">
        {error}
      </EmptyState>
    );

  if (!spec.url)
    return (
      <EmptyState icon="globe" title="Preview a dev server on this PC">
        <span className="flex flex-col items-center gap-3">
          {found === null ? (
            <Spinner />
          ) : found.length ? (
            <span className="flex flex-wrap justify-center gap-2">
              {found.map((u) => (
                <Button
                  key={u}
                  size="sm"
                  icon="globe"
                  className="font-mono"
                  onClick={() => {
                    openArtifact({ kind: "preview", root: spec.root, url: u });
                    closeArtifact(artifact.id);
                  }}
                >
                  {previewHost(u)}
                </Button>
              ))}
            </span>
          ) : (
            "No dev server is answering on the usual ports. Start one in the terminal, or type its address."
          )}
          <input
            aria-label="Address"
            placeholder="http://localhost:5173"
            className={`${inputClass} w-72 font-mono`}
            onKeyDown={(e) => {
              const v = (e.target as HTMLInputElement).value.trim();
              if (e.key === "Enter" && v) {
                openArtifact({ kind: "preview", root: spec.root, url: v });
                closeArtifact(artifact.id);
              }
            }}
          />
        </span>
      </EmptyState>
    );

  const host = target ? previewHost(target.target) : previewHost(spec.url);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {(Object.keys(DEVICES) as Device[]).map((d) => (
              <Button
                key={d}
                variant="ghost"
                size="sm"
                icon={DEVICES[d].icon}
                iconOnly
                aria-label={DEVICES[d].label}
                aria-pressed={device === d}
                title={DEVICES[d].label}
                className={device === d ? "bg-surface-raised text-text" : ""}
                onClick={() => setDevice(d)}
              />
            ))}
            <span className="px-1 font-mono text-[11px] whitespace-nowrap text-text-muted">
              {Math.round(frameW)} × {Math.round(frameH)} · {Math.round(scale * 100)}%
            </span>
            <Button
              variant="ghost"
              size="sm"
              icon="pointer"
              iconOnly
              aria-label={picking ? "Stop picking" : "Pick an element"}
              aria-pressed={picking}
              title="Pick an element"
              disabled={!connected}
              className={picking ? "bg-accent-tint text-accent" : ""}
              onClick={togglePick}
            />
          </>
        }
      >
        <Button variant="ghost" size="sm" icon="arrow-left" iconOnly aria-label="Back" onClick={() => post("back")} />
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-right"
          iconOnly
          aria-label="Forward"
          onClick={() => post("forward")}
        />
        <Button variant="ghost" size="sm" icon="refresh" iconOnly aria-label="Reload" onClick={reload} />
        <label className="flex h-7 min-w-0 flex-1 items-center gap-2 rounded-md border border-line bg-bg px-2.5 font-mono text-[12px]">
          <span
            className={`size-2 shrink-0 rounded-full ${connected ? "bg-success" : "bg-text-muted"}`}
            title={connected ? "Connected" : "Not loaded yet"}
          />
          <span className="shrink-0 text-text-muted">http://{host}</span>
          <input
            aria-label="Path"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            onKeyDown={go}
            spellCheck={false}
            className="min-w-0 flex-1 bg-transparent text-text outline-none"
          />
        </label>
        {spec.startedBy && <span className="hidden truncate text-text-muted xl:inline">{spec.startedBy}</span>}
      </SubHeader>

      <div ref={stage} className="relative min-h-0 flex-1 overflow-hidden bg-surface-sunk">
        {src && (
          <div
            className={`absolute origin-top-left bg-bg ${dev ? "rounded-lg border border-line-strong shadow-overlay" : "inset-0"}`}
            style={
              dev
                ? {
                    width: dev[0],
                    height: dev[1],
                    left: Math.max(pad / 2, (box.w - dev[0] * scale) / 2),
                    top: pad / 2,
                    transform: `scale(${scale})`,
                  }
                : undefined
            }
          >
            <iframe
              ref={frame}
              title={`Preview of ${host}`}
              src={src}
              onLoad={() => post("hello")}
              className="block size-full rounded-[inherit] border-0 bg-bg"
            />
          </div>
        )}
        {!src && (
          <div className="flex h-full items-center justify-center">
            <Spinner />
          </div>
        )}
      </div>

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
              setTool(id as typeof tool);
              setToolsOpen(true);
            }}
          />
          <span className="ml-auto flex items-center gap-1.5 pr-2">
            {tool === "console" && problems.length > 0 && (
              <Button size="sm" icon="sparkle" onClick={askToFix}>
                Ask the agent to fix {problems.length} error{problems.length === 1 ? "" : "s"}
              </Button>
            )}
            {tool !== "elements" && (logs.length > 0 || requests.length > 0) && (
              <Button
                size="sm"
                variant="ghost"
                icon="trash"
                iconOnly
                aria-label="Clear"
                onClick={() => (tool === "console" ? setLogs([]) : setRequests([]))}
              />
            )}
            <Button
              size="sm"
              variant="ghost"
              icon={toolsOpen ? "chev-d" : "chev-r"}
              iconOnly
              aria-label={toolsOpen ? "Hide developer tools" : "Show developer tools"}
              onClick={() => setToolsOpen((o) => !o)}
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
                          : "text-text-secondary"
                    }`}
                  >
                    <span className="w-10 shrink-0">{l.level === "info" || l.level === "debug" ? "log" : l.level}</span>
                    <span className="min-w-0 flex-1 break-words whitespace-pre-wrap">{l.text}</span>
                    {l.source && <span className="shrink-0 text-text-muted underline">{l.source}</span>}
                  </div>
                ))
              ) : (
                <p className="px-3 py-3 text-text-muted">
                  {connected ? "No console messages yet." : "Messages show here once the page loads."}
                </p>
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
                      <Button size="sm" icon="comment" onClick={mentionElement}>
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
    </div>
  );
}
