// The Gemini view (T-210): Central's own chat (GeminiChatScreen) on top, and Google's page behind
// it in an isolated WebView2 child webview (src-tauri/src/gemini_web/). The page is parked outside
// the window while Central's chat shows, and laid over the body when the owner asks for it or signs
// in. This component owns that switch, the page's toolbar and its place; useGeminiChat reads it.
import { useCallback, useEffect, useRef, useState } from "react";
import { Badge, Button, Callout, Icon } from "../ui";
import type { ChatSeed } from "../claudeweb/seed";
import { useOpenExternal } from "../lib/useOpenExternal";
import { geminiWebApi as api, type WebRect } from "./api";
import { continuePrompt, SEARCH, sectionAt, sectionTitle } from "./chat";
import GeminiChatScreen from "./GeminiChatScreen";
import { GeminiPanel, GeminiPanelMenu } from "./GeminiPanel";
import { displayGeminiUrl, isGeminiLogin, isGoogleSignInRejected } from "./urls";
import { geminiVisit, lastGeminiChat, leaveGemini, stayOnGemini, useGeminiChat } from "./useGeminiChat";

/** Hub UI drawn over the page: the native webview would cover it, so it is parked while present. */
const OVERLAYS = '[role="dialog"],[role="menu"],[role="listbox"],[data-hub-overlay],[data-hub-toasts] > *';

/** The unsent message, kept while another view of Central is open. */
let keptDraft = "";

/** Where a parked page is asked to be; Rust puts it outside the window at its own size. */
const PARKED: WebRect = { x: 0, y: 0, w: 1, h: 1 };

export default function GeminiWebView({ onStart }: { onStart: (seed: Omit<ChatSeed, "n">) => void }) {
  const openExternal = useOpenExternal();
  const host = useRef<HTMLDivElement>(null);
  const created = useRef(false);
  const [state, setState] = useState({ url: "", loading: true });
  const [loadedAt, setLoadedAt] = useState(() => Date.now());
  const [failed, setFailed] = useState<string | null>(null);
  const [covered, setCovered] = useState(false);
  /** Google's page instead of Central's chat: asked for, or just to sign in. */
  const [showing, setShowing] = useState<"chat" | "page" | "sign_in">("chat");
  /** The menu entry that is open on Google's page; null for the page as it is. */
  const [section, setSection] = useState<string | null>(null);
  const [draft, setDraft] = useState(keptDraft);
  useEffect(() => {
    keptDraft = draft;
  }, [draft]);
  const inTauri = "__TAURI_INTERNALS__" in window;

  const rejected = isGoogleSignInRejected(state.url);
  const onPage = showing !== "chat";
  const visible = onPage && !covered && !rejected && !failed;

  const reload = useCallback(() => {
    setFailed(null);
    setLoadedAt(Date.now());
    if (created.current) void api.go("reload").catch((e) => setFailed(String(e)));
    else {
      created.current = true;
      api.open(PARKED, false, lastGeminiChat(), geminiVisit()).catch((e) => {
        created.current = false;
        setFailed(String(e));
      });
    }
  }, []);
  const gemini = useGeminiChat({ loadedAt, failed, parked: !onPage, onReload: reload });

  const rect = useCallback((): WebRect | null => {
    const r = host.current?.getBoundingClientRect();
    if (!r || r.width <= 2 || r.height <= 2) return null;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }, []);

  // Creates the webview once, then keeps it over the body while it shows and parked otherwise.
  const sync = useCallback(() => {
    if (!inTauri) return;
    const r = visible ? rect() : null;
    if (!created.current) {
      created.current = true;
      api.open(r ?? PARKED, !!r, lastGeminiChat(), geminiVisit()).catch((e) => {
        created.current = false;
        setFailed(String(e));
      });
    } else void api.bounds(r ?? PARKED, !!r).catch(() => {});
  }, [inTauri, rect, visible]);

  // Leaving the view closes the webview to free RAM (after a running reply); the sign-in stays.
  // Runs before the page is opened below, which needs this visit's number.
  useEffect(() => {
    if (!inTauri) return;
    stayOnGemini();
    return () => {
      created.current = false;
      leaveGemini();
    };
  }, [inTauri]);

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

  // Any dialog, menu, popover or toast over the view parks the native webview until it closes.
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

  const signingIn = useRef(false);
  useEffect(() => {
    if (!inTauri) return;
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .onState((s) => {
        setState(s);
        if (s.loading) setLoadedAt(Date.now());
        // Signed in: Google is back on Gemini, so Central's chat takes over again.
        if (isGeminiLogin(s.url)) signingIn.current = true;
        else if (signingIn.current && !s.loading && s.url.startsWith("https://gemini.google.com/")) {
          signingIn.current = false;
          setShowing((now) => (now === "sign_in" ? "chat" : now));
        }
      })
      .then((u) => (gone ? u() : (off = u)));
    return () => {
      gone = true;
      off?.();
    };
  }, [inTauri]);

  const openSection = (path: string) => {
    gemini.clearNotice();
    setSection(path);
    setShowing("page");
    gemini.openSection(path);
  };
  /** Central's own chat again; Google's page needs a moment to get back to it. */
  const toChat = (go: () => void) => {
    if (onPage) setLoadedAt(Date.now());
    setSection(null);
    setShowing("chat");
    go();
  };
  // The owner also moves around on Google's page itself: the menu follows. A chat picked in Google's
  // search opens in Central; other sections keep Google's page, whose results Central may not draw.
  const { path } = gemini;
  const sectionRef = useRef(section);
  sectionRef.current = section;
  useEffect(() => {
    if (!sectionRef.current || !path) return;
    const at = sectionAt(path);
    if (at) setSection(at);
    else if (sectionRef.current === SEARCH && /\/app\/[0-9a-f]{8,}/.test(path)) {
      setLoadedAt(Date.now());
      setSection(null);
      setShowing("chat");
    }
  }, [path]);

  const signIn = () => {
    setSection(null);
    signingIn.current = false;
    setShowing("sign_in");
    void api.go("sign_in").catch((e) => setFailed(String(e)));
  };
  const onContinue = useCallback(
    (question: string | null, reply: string) => onStart({ text: continuePrompt(question, reply), mode: null }),
    [onStart],
  );
  const openInBrowser = () => openExternal(() => api.openExternal());

  if (!inTauri) {
    return (
      <div className="p-6">
        <Callout tone="info">Gemini runs inside the desktop app. Open Central to use gemini.google.com.</Callout>
      </div>
    );
  }

  const panel = {
    gemini,
    section,
    onOpenSection: openSection,
    onOpenChat: (id: string) => toChat(() => gemini.openChat(id)),
    onNewChat: () => toChat(gemini.newChat),
  };
  const withPanel = gemini.signedIn && showing !== "sign_in";
  const menu = withPanel ? <GeminiPanelMenu {...panel} /> : null;

  const chat = (
    <GeminiChatScreen
      gemini={gemini}
      menu={menu}
      draft={draft}
      onDraftChange={setDraft}
      onShowPage={() => {
        gemini.clearNotice();
        setShowing("page");
      }}
      onSignIn={signIn}
      onOpenInBrowser={openInBrowser}
      onContinue={onContinue}
    />
  );

  const sectionHeader = section && (
    <header className="flex h-13 shrink-0 items-center gap-2.5 border-b border-line px-5">
      <Button
        variant="ghost"
        size="sm"
        iconOnly
        icon="arrow-left"
        aria-label="Back to Central's chat"
        tooltip="Back to Central's chat"
        onClick={() => toChat(gemini.backToChat)}
      />
      <h1 className="min-w-0 truncate text-[15px] font-semibold text-text">
        {sectionTitle(section, gemini.notebooks)}
      </h1>
      <span className="hidden shrink-0 @4xl:block">
        <Badge icon="sparkle">Google&apos;s page</Badge>
      </span>
      <div className="flex-1" />
      {menu}
      <Button size="sm" icon="external" onClick={openInBrowser}>
        Open in browser
      </Button>
    </header>
  );

  const page = (
    <>
      {sectionHeader || (
        <div className="flex h-11 shrink-0 items-center gap-1.5 border-b border-line px-3">
          <Button size="sm" icon="chat" onClick={() => toChat(sectionAt(path) ? gemini.backToChat : () => {})}>
            Back to Central&apos;s chat
          </Button>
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
          <Button size="sm" icon="external" onClick={openInBrowser}>
            Open in browser
          </Button>
        </div>
      )}
      <div ref={host} className="relative min-h-0 flex-1">
        {failed && (
          <div className="p-6">
            <Callout tone="danger">Couldn&apos;t open the Gemini page: {failed}</Callout>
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
                <Button variant="primary" size="sm" icon="external" onClick={openInBrowser}>
                  Open gemini.google.com in browser
                </Button>
                <Button size="sm" onClick={signIn}>
                  Try again
                </Button>
              </div>
            </div>
          </div>
        )}
      </div>
    </>
  );

  return (
    // The menu folds into the header by this view's own width, since the sidebar can be resized.
    <section aria-label="Gemini" className="@container flex min-h-0 min-w-0 bg-bg">
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">{onPage ? page : chat}</div>
      {withPanel && <GeminiPanel {...panel} />}
    </section>
  );
}
