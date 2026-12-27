// Explore and Claude artifacts (T-088): Anthropic's own claude.ai pages shown inside the hub.
// The page is a native WebView2 child webview that Rust lays over this component's body `div`
// (src-tauri/src/claude_web/mod.rs); this file draws the toolbar, the unverified-content notice,
// the signed-out card, and reports where the body is on every resize. The webview is closed when
// the view unmounts; the sign-in lives in its own profile folder. Used by App for the
// "explore" and "claude-artifacts" views.
import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Callout, Icon } from "../ui";
import { claudeWebApi as api, type ClaudePage, type WebRect } from "./api";
import { useOpenExternal } from "../lib/useOpenExternal";

/** Hub UI drawn over the page: the native webview would hide it, so the page steps aside. */
const OVERLAYS = '[role="dialog"],[role="menu"],[role="listbox"],[data-hub-toasts] > *';

/** A pending close of the webview; a remount within the delay cancels it. */
let closing: ReturnType<typeof setTimeout> | null = null;

const TITLE: Record<ClaudePage, string> = { explore: "Explore", artifacts: "Claude artifacts" };

/** True when claude.ai sent the page to its sign-in screen. */
const isLogin = (url: string) => /^https:\/\/claude\.ai\/(login|logout|sign)/i.test(url);

/** Where a hidden web view sits: it is only a reader, so a pixel off to the corner. */
const HIDDEN_RECT: WebRect = { x: 0, y: 0, w: 1, h: 1 };

/** `hidden` keeps the web view alive as the data reader for the native screens and draws nothing;
 * `onState` reports every page load; `startOnLogin` skips our sign-in card (the owner already
 * pressed "Sign in"). */
export default function ClaudeWebView({
  page,
  hidden = false,
  startOnLogin = false,
  onState,
}: {
  page: ClaudePage;
  hidden?: boolean;
  startOnLogin?: boolean;
  onState?: (s: { url: string; loading: boolean }) => void;
}) {
  const openExternal = useOpenExternal();
  const host = useRef<HTMLDivElement>(null);
  const created = useRef(false);
  const [state, setState] = useState({ url: "", loading: true });
  // The parent's callback changes every render; the listener reads the latest one from here.
  const onStateRef = useRef(onState);
  useEffect(() => {
    onStateRef.current = onState;
  }, [onState]);
  const [failed, setFailed] = useState<string | null>(null);
  const [covered, setCovered] = useState(false);
  // The owner pressed "Sign in with email": show Anthropic's login page instead of our card.
  const [showLogin, setShowLogin] = useState(startOnLogin);
  const inTauri = "__TAURI_INTERNALS__" in window;

  const signedOut = isLogin(state.url);
  const cardShown = signedOut && !showLogin;
  const visible = !hidden && !covered && !cardShown && !failed;

  const rect = useCallback((): WebRect | null => {
    const r = host.current?.getBoundingClientRect();
    if (!r || r.width <= 2 || r.height <= 2) return null;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }, []);

  // Creates the webview when the view first shows, then keeps it on the body's rectangle.
  const sync = useCallback(() => {
    if (!inTauri) return;
    const r = hidden ? HIDDEN_RECT : rect();
    if (!r) return;
    if (!created.current) {
      created.current = true;
      api.open(page, r, visible).catch((e) => {
        created.current = false;
        setFailed(String(e));
      });
    } else if (visible) {
      void api.bounds(r, true).catch(() => {});
    } else {
      void api.bounds({ x: 0, y: 0, w: 1, h: 1 }, false).catch(() => {});
    }
  }, [hidden, inTauri, page, rect, visible]);

  useEffect(() => {
    sync();
    const el = host.current;
    if (!el) return;
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    window.addEventListener("resize", sync);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", sync);
    };
  }, [sync]);

  // Switching between Explore and Claude artifacts keeps the webview and navigates it.
  const lastPage = useRef(page);
  useEffect(() => {
    if (lastPage.current === page || !created.current) return;
    lastPage.current = page;
    setShowLogin(false);
    const r = rect();
    if (r) void api.open(page, r, true).catch((e) => setFailed(String(e)));
  }, [page, rect]);

  // A dialog, menu or toast over the page hides the webview until it closes.
  useEffect(() => {
    let frame = 0;
    const check = () => {
      frame = 0;
      setCovered(!!document.querySelector(OVERLAYS));
    };
    const mo = new MutationObserver(() => {
      if (!frame) frame = requestAnimationFrame(check);
    });
    mo.observe(document.body, { childList: true, subtree: true });
    return () => {
      mo.disconnect();
      cancelAnimationFrame(frame);
    };
  }, []);

  useEffect(() => {
    if (!inTauri) return;
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .onState((s) => {
        setState(s);
        onStateRef.current?.(s);
        if (!isLogin(s.url)) setShowLogin(false);
      })
      .then((u) => (gone ? u() : (off = u)));
    return () => {
      gone = true;
      off?.();
    };
  }, [inTauri]);

  // Leaving the view closes the webview (frees its memory); the sign-in stays in the profile.
  // The close is delayed, and a remount within the delay cancels it (React's double mount, a quick
  // switch between the two items), as the browser panel does.
  useEffect(() => {
    if (closing) {
      clearTimeout(closing);
      closing = null;
    }
    return () => {
      created.current = false;
      closing = setTimeout(() => {
        closing = null;
        void api.close().catch(() => {});
      }, 400);
    };
  }, []);

  if (hidden) return null;

  if (!inTauri)
    return (
      <div className="p-6">
        <Callout tone="info">
          {TITLE[page]} runs inside the desktop app. Open the app to see the claude.ai page.
        </Callout>
      </div>
    );

  return (
    <section className="flex min-h-0 min-w-0 flex-col" aria-label={TITLE[page]}>
      <div className="flex h-11 shrink-0 items-center gap-1.5 border-b border-line px-3">
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="arrow-left"
          aria-label="Back"
          onClick={() => void api.go("back")}
        />
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="arrow-right"
          aria-label="Forward"
          onClick={() => void api.go("forward")}
        />
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="refresh"
          aria-label="Reload"
          onClick={() => void api.go("reload")}
        />
        <div className="mx-1 flex h-7 min-w-0 flex-1 items-center gap-2 rounded-full border border-line bg-surface-sunk px-3 font-mono text-[12px] text-text-secondary">
          <Icon name={page === "explore" ? "globe" : "layers"} size={13} className="shrink-0" />
          <span className="truncate">{state.url.replace(/^https:\/\//, "") || "claude.ai"}</span>
        </div>
        <Button size="sm" icon="external" onClick={() => openExternal(() => api.openExternal())}>
          Open in browser
        </Button>
      </div>
      {page === "explore" && (
        <Callout tone="warning" className="rounded-none border-x-0 border-t-0">
          Anthropic doesn&apos;t verify these artifacts. Check one before you enter information or connect apps.
        </Callout>
      )}
      <div ref={host} className="relative min-h-0 flex-1">
        {failed && (
          <div className="p-6">
            <Callout tone="danger">Couldn&apos;t open the Claude page: {failed}</Callout>
          </div>
        )}
        {cardShown && (
          <div className="absolute inset-0 flex items-center justify-center p-6">
            <div className="flex w-[420px] max-w-full flex-col gap-3 rounded-lg border border-line bg-surface-card p-5">
              <h2 className="text-[15px] font-semibold text-text">Sign in to Claude to see your artifacts</h2>
              <p className="text-[12px] leading-[18px] text-text-tertiary">
                Your artifacts and templates live in your Claude account. Sign in once here; the login stays inside the
                hub&apos;s web view and the hub never reads or stores it. Email-code sign-in works best in an embedded
                view.
              </p>
              <div className="flex gap-2">
                <Button variant="primary" size="sm" onClick={() => setShowLogin(true)}>
                  Sign in with email
                </Button>
                <Button size="sm" icon="external" onClick={() => openExternal(() => api.openExternal())}>
                  Open claude.ai in browser
                </Button>
              </div>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
