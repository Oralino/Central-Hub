// The data behind Central's Gemini chat (T-210): reads Google's parked page on a timer and passes
// on what the owner does. Used by GeminiWebView, which draws the result with GeminiChatScreen.
// Google's page can't call Central (it has no IPC, on purpose), so reading it is the only way.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { geminiWebApi as api, type GeminiAct } from "./api";
import { noticeFor, PART, statusOf, type GeminiChat, type GeminiMode, type GeminiPage } from "./chat";

const FAST_MS = 350;
const SLOW_MS = 1500;
/** Tries to open Google's side menu, which holds the chat list. */
const LIST_TRIES = 5;
/** A clicked chat stays marked this long while Google's page opens it. */
const OPENING_MS = 8000;
/** A reply still running when the owner leaves the view may take this long before the page closes. */
const LEAVE_MS = 10 * 60_000;

/** Kept while the view is closed: the chat to come back to and whether a reply was running. */
const last = { chat: null as string | null, replying: false };
let leaving: ReturnType<typeof setTimeout> | null = null;
/** Rises with every visit, also across a reload of the UI, so Rust can drop a close that is late. */
let visit = 0;
export const geminiVisit = () => visit;

/** The chat a newly opened page starts in. */
export const lastGeminiChat = () => last.chat;

/** The owner is back before the page was closed. */
export function stayOnGemini() {
  if (leaving) clearTimeout(leaving);
  leaving = null;
  visit = Math.max(Date.now(), visit + 1);
}

/** Closes the page to free its memory, once a running reply is done. The short delay also covers
 * React's remount in development. */
export function leaveGemini() {
  if (leaving) clearTimeout(leaving);
  const mine = visit;
  const until = Date.now() + LEAVE_MS;
  const check = async () => {
    if (last.replying && Date.now() < until) {
      const page = await api.read().catch(() => null);
      if (visit !== mine) return; // the owner came back meanwhile
      last.replying = page?.replying ?? false;
      // A new chat gets its id only once Gemini has started to answer.
      if (page?.onGemini && page.chatId) last.chat = page.chatId;
    }
    if (last.replying && Date.now() < until) {
      leaving = setTimeout(() => void check(), SLOW_MS);
      return;
    }
    leaving = null;
    void api.close(mine).catch(() => {});
  };
  leaving = setTimeout(() => void check(), 400);
}

/** How many messages of the owner the page shows. */
const asked = (page: GeminiPage | null) => page?.messages?.filter((m) => m.role === "user").length ?? 0;

/** `loadedAt` changes when Google's page starts loading, `failed` is why it couldn't be opened. */
export function useGeminiChat({
  loadedAt,
  failed,
  parked,
  onReload,
}: {
  loadedAt: number;
  failed: string | null;
  /** The owner doesn't see Google's page, so its side menu may be opened to read the lists. */
  parked: boolean;
  onReload: () => void;
}): GeminiChat {
  const [page, setPage] = useState<GeminiPage | null>(null);
  const [now, setNow] = useState(() => Date.now());
  /** The message on its way, and how many of the owner's messages the page showed before it. */
  const [pending, setPending] = useState<{ text: string; had: number } | null>(null);
  const [opening, setOpening] = useState<{ id: string | null; until: number } | null>(null);
  const [modes, setModes] = useState<GeminiMode[] | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  /** The chat whose first message is already here. */
  const [wholeChat, setWholeChat] = useState<string | null>(null);
  const shown = useRef("");
  const parkedRef = useRef(parked);
  parkedRef.current = parked;
  const listTries = useRef(0);
  const poke = useRef<() => void>(() => {});
  const pendingRef = useRef(pending);
  pendingRef.current = pending;
  const pageRef = useRef(page);
  pageRef.current = page;
  /** Google drops its side menu on a narrow page, so the last lists stay until it has new ones. */
  const keepLists = useCallback((got: GeminiPage): GeminiPage => {
    const old = pageRef.current;
    if (!got.signedIn || !old?.signedIn) return got;
    return {
      ...got,
      chats: got.chats.length ? got.chats : old.chats,
      notebooks: got.notebooks.length ? got.notebooks : old.notebooks,
    };
  }, []);
  /** When the chat was last there on the page. */
  const seenAt = useRef(0);
  const openingRef = useRef(opening);
  openingRef.current = opening;

  useEffect(() => {
    listTries.current = 0;
  }, [loadedAt]);

  // Reads the page over and over: quickly while a reply comes in, slowly otherwise.
  useEffect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    let reading = false;
    let again = false;
    const tick = async () => {
      clearTimeout(timer);
      if (reading) {
        again = true;
        return;
      }
      reading = true;
      const got = await api.read().catch(() => null); // still loading, or busy: ask again
      reading = false;
      if (gone) return;
      // The time matters only while something is awaited; otherwise it would redraw for nothing.
      if (got?.ready && got.signedIn) seenAt.current = Date.now();
      if (!got?.ready || !got.signedIn || openingRef.current) setNow(Date.now());
      if (got) {
        const text = JSON.stringify(got);
        if (text !== shown.current) {
          shown.current = text;
          setPage(keepLists(got));
        }
        last.replying = !!got.replying;
        if (got.onGemini && got.ready) last.chat = got.chatId;
        if (parkedRef.current && got.ready && got.signedIn && !got.chats.length && listTries.current < LIST_TRIES) {
          listTries.current++;
          void api.act("show_chats").catch(() => {});
        }
      }
      const soon = again || got?.replying || pendingRef.current !== null;
      again = false;
      timer = setTimeout(() => void tick(), soon ? FAST_MS : SLOW_MS);
    };
    poke.current = () => void tick();
    void tick();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [keepLists]);

  const act = useCallback(async (action: GeminiAct, value?: string, chat?: string | null) => {
    setNotice(null);
    try {
      const done = await api.act(action, value, chat);
      if (!done.ok && done.reason !== "none") setNotice(noticeFor(action, done.reason));
      return done;
    } catch (e) {
      setNotice(`${noticeFor(action, action === "send" ? "unsure" : undefined)} (${String(e)})`);
      return { ok: false };
    } finally {
      poke.current();
    }
  }, []);

  const send = useCallback(
    async (text: string) => {
      setPending({ text, had: asked(pageRef.current) });
      // For the chat on screen, also when Google's page is still opening it.
      const chat = openingRef.current ? openingRef.current.id : (pageRef.current?.chatId ?? null);
      const done = await act("send", text, chat);
      // The page shows the message now, so read it before the copy on its way goes.
      if (done.ok) {
        const got = await api.read().catch(() => null);
        if (got) {
          shown.current = JSON.stringify(got);
          setPage(keepLists(got));
        }
      }
      setPending(null);
      return done.ok;
    },
    [act, keepLists],
  );

  const goTo = useCallback(
    (id: string | null) => {
      setOpening({ id, until: Date.now() + OPENING_MS });
      void act(id ? "open_chat" : "new_chat", id ?? undefined).then((done) => {
        if (!done.ok) setOpening(null);
      });
    },
    [act],
  );

  const loadModes = useCallback(() => {
    setModes(null);
    void act("modes").then((done) => setModes(("modes" in done && done.modes) || []));
  }, [act]);

  // Stable, so finished replies aren't drawn again whenever the page is read.
  const stop = useCallback(() => void act("stop"), [act]);
  const retry = useCallback(() => void act("retry"), [act]);
  const loadOlder = useCallback(() => {
    const chat = pageRef.current?.chatId ?? null;
    setLoadingOlder(true);
    void act("older").then((done) => {
      setLoadingOlder(false);
      if ("reason" in done && done.reason === "none") setWholeChat(chat);
    });
  }, [act]);
  const newChat = useCallback(() => goTo(null), [goTo]);
  // `last.chat` keeps its value on Google's other pages, which have no chat.
  const backToChat = useCallback(() => goTo(last.chat), [goTo]);
  const openSection = useCallback(
    (path: string) => {
      setOpening(null);
      void act("open_section", path);
    },
    [act],
  );
  const setMode = useCallback((id: string) => void act("set_mode", id), [act]);

  // Shown until the page itself is at the clicked chat.
  const chatId = page?.onGemini ? page.chatId : null;
  useEffect(() => {
    if (opening && (chatId === opening.id || now > opening.until)) setOpening(null);
  }, [opening, chatId, now]);
  const at = opening ? opening.id : chatId;

  const dialog = page?.dialog ?? null;
  const asks = dialog && dialog !== dismissed ? `Google's page says: ${dialog.replace(/\n+/g, " ")}` : null;

  // Between two chats there is nothing to show yet; an empty new chat would be the wrong thing.
  const between = !!opening?.id && chatId !== opening.id && !page?.messages?.length;
  const status = failed
    ? "error"
    : between
      ? "loading"
      : statusOf(page, now - Math.max(loadedAt, seenAt.current), seenAt.current > loadedAt);

  return useMemo<GeminiChat>(
    () => ({
      status,
      error: failed,
      notice: notice ?? asks,
      clearNotice: () => {
        setNotice(null);
        setDismissed(dialog);
      },
      messages: page?.messages ?? [],
      pending: pending && asked(page) <= pending.had ? pending.text : null,
      replying: !!page?.replying,
      chatId: at,
      title: opening?.id ? (page?.chats?.find((c) => c.id === opening.id)?.title ?? null) : (page?.title ?? null),
      chats: page?.chats ?? [],
      notebooks: page?.notebooks ?? [],
      signedIn: !!page?.signedIn,
      path: page?.path ?? null,
      mode: page?.mode ?? null,
      modes,
      loadModes,
      setMode,
      send,
      stop,
      retry,
      canLoadOlder: asked(page) >= PART && !!chatId && wholeChat !== chatId,
      loadingOlder,
      loadOlder,
      newChat,
      openChat: goTo,
      backToChat,
      openSection,
      reload: onReload,
    }),
    [
      status,
      failed,
      page,
      notice,
      asks,
      dialog,
      pending,
      at,
      opening,
      modes,
      loadModes,
      setMode,
      send,
      stop,
      retry,
      loadingOlder,
      wholeChat,
      chatId,
      loadOlder,
      newChat,
      goTo,
      backToChat,
      openSection,
      onReload,
    ],
  );
}
