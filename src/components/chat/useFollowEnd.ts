// Keeps the chat at its newest message while the owner reads there, and leaves the view alone once they
// scroll up (T-116). Used by ChatView.
import { useCallback, useEffect, useRef, useState } from "react";
import { type Transcript } from "../../chats/api";
import { type LiveItem } from "../../chats/liveRuns";

/** A scroll this soon after a touch, wheel, key or click in the chat is the owner's own. */
const SCROLLED_MS = 1000;
/** After a click in the messages, growth is what the owner opened, not something new to follow. */
const OPENED_MS = 1000;

export function useFollowEnd({
  openChat: currentChatKey,
  transcript,
  items,
  jobCount,
  askedCount,
}: {
  openChat: string | null;
  transcript: Transcript | null;
  items: LiveItem[];
  jobCount: number;
  askedCount: number;
}) {
  const endEl = useRef<HTMLDivElement | null>(null);
  // Follows the end only while the owner is there (T-116): reading up, the
  // view stays put. Sending a message or opening another chat follows the end again.
  const follow = useRef(true);
  const clickedAt = useRef(-OPENED_MS);
  const touchedAt = useRef(-SCROLLED_MS);
  const lastTop = useRef(0);
  /** Whether the end is out of view, which shows "Jump to latest" (T-207). */
  const [away, setAway] = useState(false);
  const setFollow = useCallback((on: boolean) => {
    follow.current = on;
    setAway(!on);
  }, []);
  const measure = useCallback(
    (box: Element) => setFollow(box.scrollHeight - box.scrollTop - box.clientHeight < 120),
    [setFollow],
  );
  // Braces matter: newer Chromium returns a Promise from scrollIntoView, and React treats an
  // effect's return value as its cleanup.
  const toEnd = () => {
    endEl.current?.scrollIntoView({ block: "end" });
  };

  // Text is drawn after the messages arrive, and the box shrinks when the task list opens or a phone's
  // keyboard comes up. Without this, a chat opened on the phone stayed at its top (T-208).
  const observer = useRef<ResizeObserver | null>(null);
  const end = useCallback(
    (el: HTMLDivElement | null) => {
      endEl.current = el;
      observer.current?.disconnect();
      const box = el?.closest(".overflow-y-auto");
      if (!el?.parentElement || !box) return;
      observer.current = new ResizeObserver(() => {
        if (performance.now() - clickedAt.current < OPENED_MS) measure(box);
        else if (follow.current) toEnd();
      });
      observer.current.observe(el.parentElement);
      observer.current.observe(box);
    },
    [measure],
  );

  /** Follows the end from now on, whatever the owner clicked or scrolled a moment ago. */
  const followAgain = useCallback(() => {
    clickedAt.current = -OPENED_MS;
    touchedAt.current = -SCROLLED_MS;
    setFollow(true);
  }, [setFollow]);
  useEffect(() => {
    followAgain();
  }, [currentChatKey, followAgain]);
  useEffect(() => {
    if (items[items.length - 1]?.kind === "user") followAgain();
    if (follow.current) toEnd();
  }, [transcript, items, jobCount, followAgain]);
  // A request's card adds no live item, so follow the end here too, or its buttons stay under the
  // message box (T-140).
  useEffect(() => {
    if (follow.current && askedCount) toEnd();
  }, [askedCount]);

  const feedOf = (e: React.UIEvent) => {
    const box = endEl.current?.closest(".overflow-y-auto");
    return box?.contains(e.target as Node) ? box : null;
  };
  const onFeedScroll = (e: React.UIEvent) => {
    const box = feedOf(e);
    if (!box || box !== e.target) return;
    // Only the owner scrolling up leaves the end. The event of our own scroll can arrive after more was
    // drawn, and the browser goes to the top by itself while a part of the chat loads (T-208).
    const up = box.scrollTop < lastTop.current && performance.now() - touchedAt.current < SCROLLED_MS;
    lastTop.current = box.scrollTop;
    if (up || !follow.current) measure(box);
  };
  /** The owner may have opened or closed something: a long body pushes the end away, and then the next
   * streamed word must not pull them down to it. */
  const onFeedClick = (e: React.UIEvent) => {
    const box = feedOf(e);
    if (!box) return;
    clickedAt.current = performance.now();
    follow.current = false; // until it is measured, once drawn
    requestAnimationFrame(() => measure(box));
  };
  const onTouched = () => {
    touchedAt.current = performance.now();
  };
  /** For the element around the messages, the find bar and the message box. */
  const feedEvents = {
    onScrollCapture: onFeedScroll,
    onClickCapture: onFeedClick,
    onTouchMoveCapture: onTouched,
    onWheelCapture: onTouched,
    onPointerDownCapture: onTouched,
    onKeyDownCapture: onTouched,
  };
  const jumpToLatest = () => {
    followAgain();
    toEnd();
  };

  /** Older messages are about to arrive above: leave the view where it is (T-185). */
  const stopFollowing = () => setFollow(false);

  return { end, stopFollowing, feedEvents, away, jumpToLatest };
}
