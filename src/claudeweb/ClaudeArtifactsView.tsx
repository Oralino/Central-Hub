// Claude artifacts (T-088): the owner's own claude.ai artifacts as a native list, plus the
// "Make something new" templates, each of which starts a hub chat with a starter prompt. The
// list is read from the signed-in claude.ai page by a hidden web view (`claude_artifacts_read`,
// page elements: this page has no data blob, so it is the likeliest part to need repair). When
// the page sends the reader to its sign-in screen, a card offers "Sign in to Claude", which
// shows Anthropic's own login in the view; the login stays in the web view's profile. A private
// artifact's code can't be read from outside the owner's session, so "Start chat" carries the
// title and link only. Falls back to the claude.ai page itself when the list can't be read.
import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Badge, Button, Callout, EmptyState, Icon, SectionHeader, Spinner, inputClass } from "../ui";
import { claudeWebApi as api, type MyArtifact, type MyArtifacts } from "./api";
import ClaudeWebView from "./ClaudeWebView";
import { TEMPLATES, myArtifactPrompt, templatePrompt } from "./prompts";
import type { ChatSeed } from "./seed";
import { useOpenExternal } from "../lib/useOpenExternal";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The hidden web view is created by an effect, so the first reads may find it not open yet. */
async function readWhenOpen(): Promise<MyArtifacts> {
  for (let i = 0; ; i++) {
    try {
      return await api.readMyArtifacts();
    } catch (e) {
      if (i >= 8 || !String(e).includes("isn't open")) throw e;
      await sleep(600);
    }
  }
}

export default function ClaudeArtifactsView({ onStart }: { onStart: (seed: Omit<ChatSeed, "n">) => void }) {
  const openExternal = useOpenExternal();
  const [result, setResult] = useState<MyArtifacts | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [signingIn, setSigningIn] = useState(false);
  const [site, setSite] = useState(false);
  const [query, setQuery] = useState("");
  const inTauri = "__TAURI_INTERNALS__" in window;
  const reading = useRef(false);

  const load = useCallback(() => {
    if (reading.current) return;
    reading.current = true;
    setError(null);
    setResult(null);
    readWhenOpen()
      .then(setResult)
      .catch((e) => setError(String(e)))
      .finally(() => {
        reading.current = false;
      });
  }, []);
  useEffect(() => {
    if (inTauri) load();
  }, [inTauri, load]);

  // The sign-in finished when the page leaves claude.ai's login screen: go back to Artifacts, read.
  const onState = useCallback(
    (s: { url: string; loading: boolean }) => {
      if (signingIn && !s.loading && /^https:\/\/claude\.ai\//.test(s.url) && !/\/(login|logout|sign)/.test(s.url)) {
        setSigningIn(false);
        void api
          .open("artifacts", { x: 0, y: 0, w: 1, h: 1 }, false)
          .then(load)
          .catch((e) => setError(String(e)));
      }
    },
    [signingIn, load],
  );

  if (!inTauri)
    return (
      <div className="p-6">
        <Callout tone="info">Claude artifacts runs inside the desktop app.</Callout>
      </div>
    );

  // The page itself: the sign-in, or the fallback when the list can't be read.
  if (signingIn || site)
    return (
      <div className="flex min-h-0 min-w-0 flex-col">
        <div className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-1.5">
          <Button
            size="sm"
            variant="ghost"
            icon="arrow-left"
            onClick={() => {
              setSigningIn(false);
              setSite(false);
              load();
            }}
          >
            Back to the hub&apos;s Claude artifacts
          </Button>
        </div>
        <ClaudeWebView page="artifacts" startOnLogin onState={onState} />
      </div>
    );

  const items = (result?.items ?? []).filter(
    (a) => !query.trim() || a.title.toLowerCase().includes(query.toLowerCase()),
  );

  return (
    <section className="flex min-h-0 min-w-0 flex-col" aria-label="Claude artifacts">
      {/* The reader: the web view stays hidden while this screen is up. */}
      <ClaudeWebView page="artifacts" hidden />
      <div className="flex h-[52px] shrink-0 items-center gap-3 border-b border-line px-5">
        <h1 className="text-[15px] font-semibold text-text">Claude artifacts</h1>
        <span className="flex-1" />
        <div className="w-[260px] shrink-0">
          <input
            aria-label="Search your artifacts"
            placeholder="Search your artifacts"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className={inputClass({ size: "sm" })}
          />
        </div>
        <Button size="sm" icon="external" onClick={() => openExternal(() => openUrl("https://claude.ai/artifacts"))}>
          Open claude.ai/artifacts
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-5 py-4">
        {result?.signedOut ? (
          <div className="flex flex-1 items-center justify-center">
            <div className="flex w-[440px] max-w-full flex-col gap-3 rounded-lg border border-line bg-surface-card p-5">
              <h2 className="text-[15px] font-semibold text-text">Sign in to Claude to see your artifacts</h2>
              <p className="text-[12px] leading-[18px] text-text-tertiary">
                Your artifacts live in your Claude account. Sign in once; the login stays in the hub&apos;s own web view
                and the hub never stores your password or cookies. Email-code sign-in worked in testing.
              </p>
              <div className="flex gap-2">
                <Button variant="primary" size="sm" onClick={() => setSigningIn(true)}>
                  Sign in to Claude
                </Button>
                <Button
                  size="sm"
                  icon="external"
                  onClick={() => openExternal(() => openUrl("https://claude.ai/login"))}
                >
                  Open claude.ai in browser
                </Button>
              </div>
            </div>
          </div>
        ) : (
          <>
            <div className="flex flex-col gap-3">
              <SectionHeader title="Make something new" meta="Starts a chat in the hub with a starter prompt" />
              <div className="flex flex-wrap gap-2">
                {TEMPLATES.map((t) => (
                  <Button
                    key={t}
                    size="sm"
                    icon="file"
                    onClick={() => onStart({ text: templatePrompt(t), mode: null })}
                  >
                    {t}
                  </Button>
                ))}
              </div>
            </div>
            {error && (
              <EmptyState
                icon="alert"
                title="Your artifacts couldn't be read"
                action={
                  <div className="flex gap-2">
                    <Button variant="primary" onClick={() => setSite(true)}>
                      Show the claude.ai page
                    </Button>
                    <Button onClick={load}>Try again</Button>
                  </div>
                }
              >
                The hub couldn&apos;t read your list from claude.ai, which usually means the page was redesigned. (
                {error})
              </EmptyState>
            )}
            {!result && !error && (
              <div className="flex items-center gap-2 text-[13px] text-text-tertiary" role="status">
                <Spinner /> Reading your artifacts…
              </div>
            )}
            {result && (
              <div className="flex flex-col gap-1">
                <SectionHeader title="Your artifacts" meta={`${items.length}`} />
                {items.length === 0 && (
                  <p className="pt-2 text-[13px] text-text-tertiary">
                    {query ? `Nothing matches “${query}”.` : "No artifacts on your Claude account yet."}
                  </p>
                )}
                {items.map((a) => (
                  <Row key={a.url} a={a} onStart={() => onStart({ text: myArtifactPrompt(a), mode: null })} />
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
}

/** One of the owner's artifacts: name, type, date, access, and its two actions. */
function Row({ a, onStart }: { a: MyArtifact; onStart: () => void }) {
  const openExternal = useOpenExternal();
  return (
    <div className="flex items-center gap-3 border-b border-line py-2">
      <span className="flex size-8 shrink-0 items-center justify-center rounded-md bg-surface-raised text-text-muted">
        <Icon name="file" size={14} />
      </span>
      <span className="min-w-0 flex-1 truncate text-[13px] text-text">{a.title}</span>
      {a.kind && <Badge>{a.kind}</Badge>}
      <span className="w-[56px] font-mono text-[11px] text-text-muted">{a.date}</span>
      <span className="w-[56px] text-[12px] text-text-tertiary">{a.access}</span>
      <Button size="sm" icon="chat" onClick={onStart}>
        Start chat
      </Button>
      <Button
        size="sm"
        variant="ghost"
        iconOnly
        icon="external"
        aria-label={`Open ${a.title} on claude.ai`}
        onClick={() => openExternal(() => openUrl(a.url))}
      />
    </div>
  );
}
