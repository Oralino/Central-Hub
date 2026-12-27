// Keeps the chat at its newest message while the owner reads there, and leaves the view alone once they
// scroll up (T-116). Used by ChatView.
import { useEffect, useRef, useState } from "react";
import { type Transcript } from "../../chats/api";
import { type LiveItem } from "../../chats/liveRuns";
import { NEWEST_FOLD_ID } from "./ChatTranscript";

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
  // Follows the end only while the owner is there (T-116): reading up, or after "Jump to steps", the
  // view stays put. Sending a message or opening another chat follows the end again.
  const follow = useRef(true);
  // While "Jump to steps" scrolls up smoothly, its first scroll events are still near the end, which
  // would turn following back on so the next streamed word pulls the view down again (T-119). Scroll
  // events are ignored until that scroll ends.
  const jumping = useRef(false);
  /** Ends the current jump's ignore window early (a second click starts a new one). */
  const endJump = useRef<(() => void) | null>(null);
  useEffect(() => {
    follow.current = true;
  }, [currentChatKey]);
  useEffect(() => {
    if (items[items.length - 1]?.kind === "user") follow.current = true;
    if (follow.current) end.current?.scrollIntoView({ block: "end" });
  }, [transcript, items, jobCount]);
  // A request's card adds no live item, so follow the end here too, or its buttons stay under the
  // message box (T-140).
  useEffect(() => {
    if (follow.current && askedCount) end.current?.scrollIntoView({ block: "end" });
  }, [askedCount]);
  const onFeedScroll = (e: React.UIEvent) => {
    const box = e.target as HTMLElement;
    if (jumping.current || !end.current || !box.contains(end.current)) return;
    follow.current = box.scrollHeight - box.scrollTop - box.clientHeight < 120;
  };
  // "Jump to steps" in the Working row: bring the running reply's fold into view (T-119: it shows only
  // while that fold is open, which the fold reports back).
  const [stepsRequest, setStepsRequest] = useState(0);
  const [newestFoldOpen, setNewestFoldOpen] = useState(false);
  useEffect(() => setStepsRequest(0), [currentChatKey]);
  const showSteps = () => {
    endJump.current?.();
    follow.current = false;
    jumping.current = true;
    setStepsRequest((n) => n + 1);
    requestAnimationFrame(() => {
      const fold = document.getElementById(NEWEST_FOLD_ID);
      const box = fold?.closest(".overflow-y-auto");
      const settle = () => {
        if (endJump.current !== settle) return;
        endJump.current = null;
        jumping.current = false;
        clearTimeout(timer);
        box?.removeEventListener("scrollend", settle);
      };
      endJump.current = settle;
      box?.addEventListener("scrollend", settle);
      // No scrollend when there was nothing to scroll; never leave scroll events ignored.
      const timer = setTimeout(settle, 1500);
      fold?.scrollIntoView({
        block: "start",
        behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
      });
    });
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
  const stopFollowing = () => {
    follow.current = false;
  };

  return { end, stopFollowing, onFeedScroll, stepsRequest, newestFoldOpen, setNewestFoldOpen, showSteps };
}
