// Explore (T-088): Claude's public gallery as native hub screens. The core reads the page's data
// in a hidden private web view (`claude_explore_read`, no Claude login involved) and this view
// draws Explore's own groupings as cards, with search, a detail panel, "View code" and "Start
// chat in Central", which hands a prepared first message to the new-chat screen through
// `onStart`. When the data can't be read (the page changed), it offers the claude.ai page itself.
import { useCallback, useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, Callout, Dialog, EmptyState, SectionHeader, Spinner, inputClass } from "../ui";
import { claudeWebApi as api, type ExploreData, type ExplorePick } from "./api";
import ArtifactCard from "./ArtifactCard";
import ClaudeWebView from "./ClaudeWebView";
import StartChatDialog from "./StartChatDialog";
import type { ChatSeed } from "./seed";
import { useOpenExternal } from "../lib/useOpenExternal";

interface Section {
  key: string;
  title: string;
  text?: string;
  picks: ExplorePick[];
}

/** Explore's own groups in page order: the featured carousel, then each titled collection, then
 * whatever is left. Groups that point at an unknown id are trimmed, not an error. */
function buildSections(data: ExploreData): Section[] {
  const byId = new Map(data.artifacts.map((a) => [a.id, a]));
  const out: Section[] = [];
  const used = new Set<string>();
  data.modules.forEach((m, i) => {
    const picks = (m.picks ?? []).map((id) => byId.get(id)).filter((p): p is ExplorePick => !!p);
    if (picks.length === 0) return;
    if (m.type === "carousel") out.push({ key: `m${i}`, title: "Featured", picks });
    else if (m.type === "collection" && m.title)
      out.push({ key: `m${i}`, title: m.title, text: typeof m.text === "string" ? m.text : undefined, picks });
    else return;
    picks.forEach((p) => used.add(p.id));
  });
  const rest = data.artifacts.filter((a) => !used.has(a.id));
  if (rest.length) out.push({ key: "rest", title: out.length ? "More artifacts" : "Artifacts", picks: rest });
  return out;
}

const matches = (p: ExplorePick, q: string) =>
  `${p.title} ${p.description} ${p.creator ?? ""}`.toLowerCase().includes(q.toLowerCase());

export default function ExploreView({ onStart }: { onStart: (seed: Omit<ChatSeed, "n">) => void }) {
  const openExternal = useOpenExternal();
  const [data, setData] = useState<ExploreData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [site, setSite] = useState(false);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<ExplorePick | null>(null);
  const [starting, setStarting] = useState<ExplorePick | null>(null);
  const [code, setCode] = useState<{ pick: ExplorePick; html: string | null; error: string | null } | null>(null);
  const inTauri = "__TAURI_INTERNALS__" in window;

  const load = useCallback(() => {
    setError(null);
    setData(null);
    api
      .readExplore()
      .then(setData)
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    if (inTauri) load();
  }, [inTauri, load]);

  const sections = useMemo(() => (data ? buildSections(data) : []), [data]);
  const found = useMemo(
    () => (data && query.trim() ? data.artifacts.filter((a) => matches(a, query.trim())) : null),
    [data, query],
  );

  const viewCode = (pick: ExplorePick) => {
    setCode({ pick, html: null, error: null });
    api
      .artifactSource(pick.id, pick.ver)
      .then((s) => setCode({ pick, html: s.html, error: null }))
      .catch((e) => setCode({ pick, html: null, error: String(e) }));
  };

  if (!inTauri)
    return (
      <div className="p-6">
        <Callout tone="info">Explore runs inside the desktop app.</Callout>
      </div>
    );
  if (site)
    return (
      <div className="flex min-h-0 min-w-0 flex-col">
        <div className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-1.5">
          <Button size="sm" variant="ghost" icon="arrow-left" onClick={() => setSite(false)}>
            Back to the hub&apos;s Explore
          </Button>
        </div>
        <ClaudeWebView page="explore" />
      </div>
    );

  return (
    <section className="flex min-h-0 min-w-0 flex-col" aria-label="Explore">
      <div className="flex h-[52px] shrink-0 items-center gap-3 border-b border-line px-5">
        <h1 className="text-[15px] font-semibold text-text">Explore</h1>
        {data && (
          <span className="text-[12px] whitespace-nowrap text-text-muted">{data.artifacts.length} artifacts</span>
        )}
        <span className="flex-1" />
        <div className="w-[260px] shrink-0">
          <input
            aria-label="Search artifacts"
            placeholder="Search artifacts"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className={inputClass({ size: "sm" })}
          />
        </div>
        <Button size="sm" icon="external" onClick={() => openExternal(() => openUrl("https://claude.ai/explore"))}>
          Open claude.ai/explore
        </Button>
      </div>
      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_auto]">
        <div className="flex min-h-0 flex-col gap-5 overflow-y-auto px-5 py-4">
          <Callout tone="warning">
            Anthropic doesn&apos;t verify these artifacts. They are written by other people; check one before you run it
            or enter information.
          </Callout>
          {error && (
            <EmptyState
              icon="alert"
              title="Explore has changed"
              action={
                <div className="flex gap-2">
                  <Button variant="primary" onClick={() => setSite(true)}>
                    Show the claude.ai page
                  </Button>
                  <Button onClick={load}>Try again</Button>
                </div>
              }
            >
              The hub couldn&apos;t read the artifact list from claude.ai, which usually means the page was redesigned.
              You can still use the page itself. ({error})
            </EmptyState>
          )}
          {!data && !error && (
            <div className="flex items-center gap-2 text-[13px] text-text-tertiary" role="status">
              <Spinner /> Loading Explore…
            </div>
          )}
          {found ? (
            <div className="flex flex-col gap-3">
              <SectionHeader title="Search results" meta={`${found.length}`} />
              {found.length === 0 && <p className="text-[13px] text-text-tertiary">Nothing matches “{query}”.</p>}
              <Grid picks={found} selected={selected} onOpen={setSelected} />
            </div>
          ) : (
            sections.map((s) => (
              <div key={s.key} className="flex flex-col gap-3">
                <SectionHeader title={s.title} meta={s.text} />
                <Grid picks={s.picks} selected={selected} onOpen={setSelected} />
              </div>
            ))
          )}
        </div>
        {selected && (
          <Detail
            pick={selected}
            onClose={() => setSelected(null)}
            onStart={() => setStarting(selected)}
            onCode={() => viewCode(selected)}
          />
        )}
      </div>
      {starting && (
        <StartChatDialog
          pick={starting}
          onClose={() => setStarting(null)}
          onStart={(seed) => {
            setStarting(null);
            onStart(seed);
          }}
        />
      )}
      {code && (
        <Dialog
          open
          size="lg"
          onClose={() => setCode(null)}
          title={`Code of "${code.pick.title}"`}
          description="As the hub would send it: the frame runtime and bundled libraries are left out. Written by someone else; read it, don't trust it."
          footer={<Button onClick={() => setCode(null)}>Close</Button>}
        >
          {code.error && <Callout tone="danger">{code.error}</Callout>}
          {!code.html && !code.error && (
            <div className="flex items-center gap-2 text-[13px] text-text-tertiary" role="status">
              <Spinner /> Downloading…
            </div>
          )}
          {code.html && (
            <pre className="max-h-[60vh] overflow-auto rounded-md border border-line bg-surface-sunk p-3 font-mono text-[11px] leading-[16px] whitespace-pre-wrap text-text-secondary">
              {code.html}
            </pre>
          )}
        </Dialog>
      )}
    </section>
  );
}

/** A responsive grid of cards. */
function Grid({
  picks,
  selected,
  onOpen,
}: {
  picks: ExplorePick[];
  selected: ExplorePick | null;
  onOpen: (p: ExplorePick) => void;
}) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-3">
      {picks.map((p) => (
        <ArtifactCard key={p.id} pick={p} selected={selected?.id === p.id} onOpen={() => onOpen(p)} />
      ))}
    </div>
  );
}

/** The detail panel for one artifact. */
function Detail({
  pick,
  onClose,
  onStart,
  onCode,
}: {
  pick: ExplorePick;
  onClose: () => void;
  onStart: () => void;
  onCode: () => void;
}) {
  const openExternal = useOpenExternal();
  return (
    <aside
      className="flex w-[360px] flex-col gap-3 overflow-y-auto border-l border-line bg-surface-sunk p-4"
      aria-label="Artifact details"
    >
      <div className="flex items-start justify-between gap-2">
        <h2 className="text-[15px] font-semibold text-text">{pick.title}</h2>
        <Button size="sm" variant="ghost" iconOnly icon="x" aria-label="Close details" onClick={onClose} />
      </div>
      {pick.thumb && (
        <img
          src={pick.thumb}
          alt=""
          referrerPolicy="no-referrer"
          className="h-[160px] w-full rounded-md bg-surface-card object-cover"
        />
      )}
      <p className="text-[12px] leading-[18px] text-text-secondary">{pick.description}</p>
      <dl className="grid grid-cols-[80px_1fr] gap-x-2.5 gap-y-1.5 text-[12px]">
        <dt className="text-text-muted">Creator</dt>
        <dd className="text-text-secondary">{pick.creator ? `@${pick.creator}` : "Unknown"}</dd>
        <dt className="text-text-muted">Listed</dt>
        <dd className="font-mono text-text-secondary">{pick.listedOn ?? "Unknown"}</dd>
        <dt className="text-text-muted">Views</dt>
        <dd className="font-mono text-text-secondary tabular-nums">{pick.views.toLocaleString()}</dd>
        <dt className="text-text-muted">Copies</dt>
        <dd className="font-mono text-text-secondary tabular-nums">{pick.copies.toLocaleString()}</dd>
      </dl>
      <Callout tone="warning">Written by another person. Its code is shown to a model as untrusted text.</Callout>
      <Button variant="primary" icon="chat" className="w-full justify-center" onClick={onStart}>
        Start chat in Central
      </Button>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" icon="eye" onClick={onCode}>
          View code
        </Button>
        <Button size="sm" icon="external" onClick={() => openExternal(() => openUrl(`https://claude.ai${pick.path}`))}>
          Open on claude.ai
        </Button>
      </div>
    </aside>
  );
}
