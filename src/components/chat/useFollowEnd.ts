// Keeps the chat at its newest message while the owner reads there, and leaves the view alone once they
// scroll up (T-116). Used by ChatView.
import { useEffect, useRef, useState } from "react";
import { type Transcript } from "../../chats/api";
import { type LiveItem } from "../../chats/liveRuns";

export function useFollowEnd({
  openChat: currentChatKey,
  transcript,
  items,
  jobCount,
  askedCount,
  trayRoom,
}: {
  openChat: string | null;
  transcript: Transcript | null;
  items: LiveItem[];
  jobCount: number;
  askedCount: number;
  /** Pixels the changed-files bar covers above the message box (T-097). */
  trayRoom: number;
}) {
  const end = useRef<HTMLDivElement>(null);
  const prevTrayRoom = useRef(0);
  // Braces matter: newer Chromium returns a Promise from scrollIntoView, and React treats an
  // effect's return value as its cleanup.
  // Follows the end only while the owner is there (T-116): reading up, the
  // view stays put. Sending a message or opening another chat follows the end again.
  const follow = useRef(true);
  /** Whether the end is out of view, which shows "Jump to latest" (T-207). */
  const [away, setAway] = useState(false);
  const setFollow = (on: boolean) => {
    follow.current = on;
    setAway(!on);
  };
  useEffect(() => {
    setFollow(true);
  }, [currentChatKey]);
  useEffect(() => {
    if (items[items.length - 1]?.kind === "user") setFollow(true);
    if (follow.current) end.current?.scrollIntoView({ block: "end" });
  }, [transcript, items, jobCount]);
  // A request's card adds no live item, so follow the end here too, or its buttons stay under the
  // message box (T-140).
  useEffect(() => {
    if (follow.current && askedCount) end.current?.scrollIntoView({ block: "end" });
  }, [askedCount]);
  const measure = (box: Element) => setFollow(box.scrollHeight - box.scrollTop - box.clientHeight < 120);
  const onFeedScroll = (e: React.UIEvent) => {
    const box = e.target as HTMLElement;
    if (end.current && box.contains(end.current)) measure(box);
  };
  /** After the owner opened or closed something: a long body pushes the end away, and then the next
   * streamed word must not pull them down to it. */
  const onToggleWork = () => {
    follow.current = false; // until it is measured, once drawn
    requestAnimationFrame(() => {
      const box = end.current?.closest(".overflow-y-auto");
      if (box) measure(box);
    });
  };
  const jumpToLatest = () => {
    setFollow(true);
    end.current?.scrollIntoView({ block: "end" });
  };

  // T-097: the changed-files bar covers the bottom of the transcript and the column gets extra
  // padding for it. When the owner was reading the end, follow it up so the last answer stays in
  // view; when they had scrolled up, leave the view alone.
  useEffect(() => {
    const grew = trayRoom - prevTrayRoom.current;
    prevTrayRoom.current = trayRoom;
    if (grew <= 0) return;
    const el = end.current;
    const box = el?.closest(".overflow-y-auto");
    if (!el || !box) return;
    // The padding already grew by `grew`; measure from where the end was before that.
    if (box.scrollHeight - box.scrollTop - box.clientHeight - grew < 120)
      el.scrollIntoView({ block: "end", behavior: "smooth" });
  }, [trayRoom]);

  /** Older messages are about to arrive above: leave the view where it is (T-185). */
  const stopFollowing = () => setFollow(false);

  return { end, stopFollowing, onFeedScroll, onToggleWork, away, jumpToLatest };
}
