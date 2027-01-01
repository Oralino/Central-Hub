// The phone's browser tool: a picture of the page open on the PC for this chat, refreshed while it
// is on screen, with taps, drags and typing sent back. Shown by ToolsScreen.
import { useEffect, useRef, useState, type FormEvent, type PointerEvent } from "react";
import { Button, Callout, Field, Spinner } from "../ui";
import { browserApi, type PhoneGo, type PhoneTouch, type PhoneView } from "./browserApi";
import { scaleTouch } from "./toolsKeys";
import { NOT_CONFIRMED } from "./transport";

const AFTER_ACTION_MS = 250;
const IDLE_MS = 2000;
const SCROLL_MS = 100;
/** A finger that moved less than this tapped. */
const DRAG_PX = 8;

/** Fetches the page's picture: soon after `kick`, else every two seconds, one request at a time,
 * and not at all while the phone's screen is hidden. */
function usePicture(id: string | null) {
  const [view, setView] = useState<PhoneView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const kick = useRef<() => void>(() => {});
  /** The owner didn't confirm: ask again only when they tap, not with every picture. */
  const [refused, setRefused] = useState(false);

  useEffect(() => {
    setView(null);
    setError(null);
    if (!id || refused) return;
    let alive = true;
    let busy = false;
    let again = false;
    let soon = false;
    let fails = 0;
    let timer: number | undefined;
    const schedule = (ms: number) => {
      window.clearTimeout(timer);
      if (alive) timer = window.setTimeout(() => void run(), ms);
    };
    const run = async () => {
      window.clearTimeout(timer);
      soon = false;
      if (!alive || busy || document.hidden) return;
      busy = true;
      try {
        const next = await browserApi.view(id);
        fails = 0;
        if (alive) {
          setView(next);
          setError(null);
        }
      } catch (e) {
        busy = false;
        if (alive && e === NOT_CONFIRMED) return setRefused(true);
        fails = Math.min(fails + 1, 4);
        if (alive) setError(String(e));
      }
      busy = false;
      soon = again;
      again = false;
      const delay = fails > 0 ? Math.min(IDLE_MS * 2 ** fails, 30_000) : soon ? AFTER_ACTION_MS : IDLE_MS;
      schedule(delay);
    };
    kick.current = () => {
      fails = 0;
      if (busy) again = true;
      else if (!soon) {
        // Not pushed back by later actions, so a long drag still updates.
        soon = true;
        schedule(AFTER_ACTION_MS);
      }
    };
    const onVisibility = () => {
      if (document.hidden) window.clearTimeout(timer);
      else {
        fails = 0;
        void run();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    void run();
    return () => {
      alive = false;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
      kick.current = () => {};
    };
  }, [id, refused]);

  return { view, error, refused, retry: () => setRefused(false), refresh: () => kick.current() };
}

type Props = {
  owner: string;
  root: string | null;
  /** A page to open at once, asked for by "Open in browser" in a viewer (T-226). */
  ask?: string;
  /** The page in `ask` is being opened, so it isn't asked for again. */
  onAsked: () => void;
};

export default function BrowserScreen({ owner, root, ask, onAsked }: Props) {
  const [id, setId] = useState<string | null>(null);
  const [listing, setListing] = useState(true);
  const [failed, setFailed] = useState<string | null>(null);
  /** The address being typed; null shows the page's own. */
  const [draft, setDraft] = useState<string | null>(null);
  const [text, setText] = useState("");
  const picture = usePicture(id);
  const { view } = picture;

  // Opens the asked page instead of listing the open ones: showing the old page first would ask the owner
  // to confirm that one too. Not opened (cancelled, a file the PC refuses): its address stays, to try again.
  const opening = useRef(false);
  useEffect(() => {
    if (!ask || opening.current) return;
    opening.current = true;
    onAsked();
    browserApi
      .open(owner, ask)
      .then(setId, (e) => {
        setDraft(ask);
        setFailed(String(e));
      })
      .finally(() => {
        opening.current = false;
        setListing(false);
      });
  }, [ask, owner, onAsked]);

  useEffect(() => {
    if (opening.current) return;
    let alive = true;
    browserApi
      .list(owner)
      .then((pages) => alive && setId(pages[pages.length - 1]?.id ?? null))
      .catch((e) => alive && setFailed(String(e)))
      .finally(() => alive && setListing(false));
    return () => {
      alive = false;
    };
  }, [owner]);

  /** Runs one action on the PC, shows what went wrong and asks for a new picture. */
  const act = (run: Promise<unknown>) =>
    void run
      .then(
        () => setFailed(null),
        (e) => setFailed(String(e)),
      )
      .finally(picture.refresh);
  const touch = (action: PhoneTouch) => id && act(browserApi.touch(id, action));
  const go = (action: PhoneGo, url: string | null = null) => id && act(browserApi.go(id, action, url, root));

  const submitAddress = (e: FormEvent) => {
    e.preventDefault();
    const url = (draft ?? view?.url ?? "").trim();
    if (!url) return;
    setDraft(null);
    if (id) go("go", url);
    else act(browserApi.open(owner, url).then(setId));
  };

  const drag = useRef<{ x: number; y: number; lastY: number; moved: boolean; dy: number } | null>(null);
  const sentAt = useRef(0);
  const flush = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(flush.current), []);

  /** Sends the drag gathered so far, at most one scroll every 100 ms. */
  const scroll = (held: { x: number; y: number; dy: number }) => {
    window.clearTimeout(flush.current);
    const send = () => {
      const dy = Math.round(held.dy);
      if (!dy) return;
      held.dy = 0;
      sentAt.current = Date.now();
      touch({ kind: "scroll", x: held.x, y: held.y, dy });
    };
    const wait = SCROLL_MS - (Date.now() - sentAt.current);
    if (wait <= 0) send();
    else flush.current = window.setTimeout(send, wait);
  };

  const down = (e: PointerEvent<HTMLImageElement>) => {
    if (!view || !e.isPrimary) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const at = scaleTouch(e.clientX, e.clientY, e.currentTarget.getBoundingClientRect(), view);
    drag.current = { ...at, lastY: e.clientY, moved: false, dy: 0 };
  };
  const move = (e: PointerEvent<HTMLImageElement>) => {
    const held = drag.current;
    if (!held || !view || !e.isPrimary) return;
    if (!held.moved && Math.abs(e.clientY - held.lastY) < DRAG_PX) return;
    held.moved = true;
    const shown = e.currentTarget.getBoundingClientRect().width;
    // A finger going up moves the page down, as on the phone itself.
    held.dy += (held.lastY - e.clientY) * (shown > 0 ? view.width / shown : 1);
    held.lastY = e.clientY;
    scroll(held);
  };
  const up = (e: PointerEvent<HTMLImageElement>) => {
    const held = drag.current;
    drag.current = null;
    if (!held || !e.isPrimary) return;
    if (held.moved) scroll(held);
    else touch({ kind: "tap", x: held.x, y: held.y });
  };

  const send = (e: FormEvent) => {
    e.preventDefault();
    if (!text) return;
    touch({ kind: "text", text });
    setText("");
  };

  if (listing)
    return (
      <div className="flex flex-1 items-center justify-center">
        <Spinner />
      </div>
    );

  const error = failed ?? picture.error;
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-3">
      <form onSubmit={submitAddress} className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <Field
            label="Address"
            mono
            inputMode="url"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            className="min-h-10 text-base"
            value={draft ?? view?.url ?? ""}
            onChange={(e) => setDraft(e.target.value)}
          />
        </div>
        <Button type="submit" size="touch">
          {id ? "Go" : "Open page"}
        </Button>
      </form>
      {error && <Callout tone="danger">{error}</Callout>}
      {id && (
        <>
          <div className="flex gap-2">
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="arrow-left"
              aria-label="Back one page"
              onClick={() => go("back")}
            />
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="arrow-right"
              aria-label="Forward one page"
              onClick={() => go("forward")}
            />
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="refresh"
              aria-label="Reload"
              onClick={() => go("reload")}
            />
          </div>
          <div className="shrink-0 overflow-hidden rounded-lg border border-line">
            {view ? (
              <img
                src={view.image}
                alt={`Picture of the page: ${view.title || view.url}`}
                draggable={false}
                className="block h-auto w-full touch-none select-none"
                onPointerDown={down}
                onPointerMove={move}
                onPointerUp={up}
                onPointerCancel={() => (drag.current = null)}
              />
            ) : (
              <div className="flex justify-center p-6">
                {picture.refused ? (
                  <Button size="touch" onClick={picture.retry}>
                    Confirm to see the page
                  </Button>
                ) : (
                  <Spinner />
                )}
              </div>
            )}
          </div>
          <form onSubmit={send} className="flex items-end gap-2">
            <div className="min-w-0 flex-1">
              <Field
                label="Type into the page"
                autoCapitalize="none"
                className="min-h-10 text-base"
                value={text}
                onChange={(e) => setText(e.target.value)}
              />
            </div>
            <Button type="submit" size="touch" disabled={!text}>
              Send
            </Button>
          </form>
          <div className="flex gap-2">
            <Button size="touch" variant="ghost" onClick={() => touch({ kind: "key", key: "Enter" })}>
              Enter
            </Button>
            <Button size="touch" variant="ghost" onClick={() => touch({ kind: "key", key: "Backspace" })}>
              Backspace
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
