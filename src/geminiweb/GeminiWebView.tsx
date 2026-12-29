// Embedded Gemini web view (T-210): Google's gemini.google.com shown inside Central in an
// isolated WebView2 child webview (src-tauri/src/gemini_web/mod.rs). Mirrors ClaudeWebView:
// owns the toolbar, sign-in and blocked-login cards, hides under overlays, and closes the
// webview on unmount while keeping the Google sign-in persisted in its own profile folder.
import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Callout, Icon } from "../ui";
import { useOpenExternal } from "../lib/useOpenExternal";
import { geminiWebApi as api, type WebRect } from "./api";
import { displayGeminiUrl, isGeminiLogin, isGoogleSignInRejected } from "./urls";

/** Hub UI drawn over the page: the native webview would cover it, so it hides while present. */
const OVERLAYS = '[role="dialog"],[role="menu"],[role="listbox"],[data-hub-overlay],[data-hub-toasts] > *';

/** Pending close of the child webview; a remount within the delay cancels it (React strict mode). */
let closing: ReturnType<typeof setTimeout> | null = null;

export default function GeminiWebView() {
  const openExternal = useOpenExternal();
  const host = useRef<HTMLDivElement>(null);
  const created = useRef(false);
  const [state, setState] = useState({ url: "", loading: true });
  const [failed, setFailed] = useState<string | null>(null);
  const [covered, setCovered] = useState(false);
  // Set once the owner clicks "Sign in with Google" or already interacted with gemini.google.com.
  const [showLogin, setShowLogin] = useState(false);
  const sawGeminiPage = useRef(false);
  const inTauri = "__TAURI_INTERNALS__" in window;

  const rejected = isGoogleSignInRejected(state.url);
  const signedOut = isGeminiLogin(state.url) && !rejected;
  const cardShown = signedOut && !showLogin && !sawGeminiPage.current;
  const visible = !covered && !cardShown && !rejected && !failed;

  const rect = useCallback((): WebRect | null => {
    const r = host.current?.getBoundingClientRect();
    if (!r || r.width <= 2 || r.height <= 2) return null;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }, []);

  // Creates the webview on first layout, then keeps its bounds synced with the body container.
  const sync = useCallback(() => {
    if (!inTauri) return;
    const r = rect();
    if (!r) return;
    if (!created.current) {
      created.current = true;
      api.open(r, visible).catch((e) => {
        created.current = false;
        setFailed(String(e));
      });
    } else if (visible) {
      void api.bounds(r, true).catch(() => {});
    } else {
      void api.bounds({ x: 0, y: 0, w: 1, h: 1 }, false).catch(() => {});
    }
  }, [inTauri, rect, visible]);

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

  // Any dialog, menu, popover or toast over the view hides the native webview until it closes.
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
    check();
    return () => {
      mo.disconnect();
      if (frame) cancelAnimationFrame(frame);
    };
  }, []);

  useEffect(() => {
    if (!inTauri) return;
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .onState((s) => {
        setState(s);
        if (s.url && !isGeminiLogin(s.url)) {
          sawGeminiPage.current = true;
          setShowLogin(false);
        }
      })
      .then((u) => (gone ? u() : (off = u)));
    return () => {
      gone = true;
      off?.();
    };
  }, [inTauri]);

  // Leaving the view closes the webview after a short delay to free RAM while keeping the profile.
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

  const retrySignIn = () => {
    sawGeminiPage.current = false;
    setShowLogin(true);
    void api.go("new_chat").catch((e) => setFailed(String(e)));
  };

  if (!inTauri) {
    return (
      <div className="p-6">
        <Callout tone="info">Gemini runs inside the desktop app. Open Central to use gemini.google.com.</Callout>
      </div>
    );
  }

  return (
    <section className="flex min-h-0 min-w-0 flex-col" aria-label="Gemini">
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
        <div className="mx-1 flex h-7 min-w-0 flex-1 items-center gap-2 rounded-full border border-line bg-surface-sunk px-3 font-mono text-xs text-text-secondary">
          <Icon name="sparkle" size={13} className="shrink-0" />
          <span className="truncate">{displayGeminiUrl(state.url)}</span>
        </div>
        <Button variant="ghost" size="sm" icon="plus" onClick={() => void api.go("new_chat")}>
          New chat
        </Button>
        <Button size="sm" icon="external" onClick={() => openExternal(() => api.openExternal())}>
          Open in browser
        </Button>
      </div>
      <div ref={host} className="relative min-h-0 flex-1">
        {failed && (
          <div className="p-6">
            <Callout tone="danger">Couldn&apos;t open the Gemini page: {failed}</Callout>
          </div>
        )}
        {cardShown && (
          <div className="absolute inset-0 flex items-center justify-center p-6">
            <div className="flex w-full max-w-md flex-col gap-3 rounded-lg border border-line bg-surface-card p-5">
              <h2 className="text-sm font-semibold text-text">Sign in to Gemini</h2>
              <p className="text-xs leading-5 text-text-tertiary">
                Gemini runs inside Central&apos;s isolated web view using your gemini.google.com quota, separate from
                Antigravity. Sign in once here; Central never reads or stores your Google session.
              </p>
              <div className="flex gap-2">
                <Button variant="primary" size="sm" onClick={() => setShowLogin(true)}>
                  Sign in with Google
                </Button>
                <Button size="sm" icon="external" onClick={() => openExternal(() => api.openExternal())}>
                  Open in browser
                </Button>
              </div>
            </div>
          </div>
        )}
        {rejected && (
          <div className="absolute inset-0 flex items-center justify-center p-6">
            <div className="flex w-full max-w-md flex-col gap-3 rounded-lg border border-line bg-surface-card p-5">
              <h2 className="text-sm font-semibold text-text">Google blocked sign-in in this view</h2>
              <Callout tone="warning">
                Google sometimes blocks accounts.google.com inside embedded web views. Open Gemini in your default
                browser instead.
              </Callout>
              <div className="flex gap-2">
                <Button
                  variant="primary"
                  size="sm"
                  icon="external"
                  onClick={() => openExternal(() => api.openExternal())}
                >
                  Open gemini.google.com in browser
                </Button>
                <Button size="sm" onClick={retrySignIn}>
                  Try again
                </Button>
              </div>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
