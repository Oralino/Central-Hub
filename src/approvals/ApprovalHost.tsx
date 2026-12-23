// Shows the approval requests (T-065): a modal for the chat in view (mockup a, b, d), and a card
// docked bottom right for job workers and other chats (c, g) with the queue count. The card has
// Deny and Review only: the owner allows after seeing the full request. Mounted once by App.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Job } from "../jobs/api";
import { api as chatsApi } from "../chats/client";
import { Badge, Button, Icon } from "../ui";
import type { ApprovalRequest } from "./api";
import { ApprovalDialog } from "./ApprovalDialog";
import { shortAction } from "./describe";
import { answer, setChatInView, useApprovals } from "./store";

/** The docked card's width and edge gap, and the room the changed-files chip takes above the message box. */
const DOCK_WIDTH = 300;
const EDGE = 16;
const CHIP_ROOM = 32;
/** Once lifted, the card also steps left of the rail, whose buttons it would reach. */
const PAST_RAIL = 80;

/** Where the docked card sits, from the bottom and the right: above the message box when the window is so narrow
 * that the card would cover it (T-140), else at the corner. Measured again on every render of the
 * host (a view change) and whenever the box or the window changes size. */
function useClearOfComposer(card: React.RefObject<HTMLElement | null>): { bottom: number; right: number } {
  const [bottom, setBottom] = useState(EDGE);
  const [right, setRight] = useState(EDGE);
  useLayoutEffect(() => {
    const box = document.querySelector("[data-composer]");
    const place = () => {
      const r = box?.getBoundingClientRect();
      const height = card.current?.offsetHeight ?? 0;
      const covers = !!r && r.width > 0 && r.right > window.innerWidth - DOCK_WIDTH - EDGE;
      const above = covers ? window.innerHeight - r.top + CHIP_ROOM : EDGE;
      setBottom(Math.max(EDGE, Math.min(above, window.innerHeight - height - EDGE)));
      setRight(covers ? PAST_RAIL : EDGE);
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(document.body);
    if (box) ro.observe(box);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  });
  return { bottom, right };
}

export function ApprovalHost({
  chatInView,
  newChatShowing,
  jobs,
}: {
  chatInView: string | null;
  /** The new-chat screen is on view, so a question from a chat with no id yet has a card to sit in. */
  newChatShowing: boolean;
  jobs: Job[];
}) {
  const { pending } = useApprovals();
  const [reviewing, setReviewing] = useState<string | null>(null);
  const titles = useChatTitles(pending);
  const card = useRef<HTMLElement>(null);
  const place = useClearOfComposer(card);

  useEffect(() => setChatInView(chatInView), [chatInView]);

  const inView = (r: ApprovalRequest) =>
    r.source.kind === "chat" &&
    ((chatInView !== null && r.source.chatId === chatInView) ||
      // Dev mocks shown with no chat open stand for the chat in view.
      (r.id.startsWith("mock-") && r.source.chatId === null));
  // A request of the chat in view is a card in that chat (questions T-089, permissions T-089), not a dialog or this card.
  // `chatId` null is a chat with no id yet: only the new-chat screen shows its card. Matching null to
  // "no chat open" would hide the question everywhere once the owner left the chat view.
  // Permission requests of the chat in view are cards in that chat too (T-089), not a pop-up.
  const inChat = (r: ApprovalRequest) =>
    r.source.kind === "chat" &&
    (r.source.chatId === null
      ? r.kind === "question" && newChatShowing
      : chatInView !== null && r.source.chatId === chatInView);
  const waiting = pending.filter((r) => !inChat(r));
  const modal =
    waiting.find((r) => r.id === reviewing && r.kind !== "question") ??
    waiting.find((r) => inView(r) && r.kind !== "question") ??
    null;
  const rest = waiting.filter((r) => r !== modal);

  const jobOf = (r: ApprovalRequest) =>
    r.source.kind === "job" ? jobs.find((j) => j.id === (r.source as { jobId: string }).jobId) : undefined;
  const chatTitle = (r: ApprovalRequest) =>
    r.asker ? undefined : r.source.kind === "chat" && r.source.chatId ? titles[r.source.chatId] : undefined;

  if (modal) {
    return (
      <ApprovalDialog
        key={modal.id}
        request={modal}
        others={rest}
        chatTitle={chatTitle(modal)}
        job={jobOf(modal)}
        onAnswer={async (a) => {
          await answer(modal, a);
          setReviewing(null);
        }}
      />
    );
  }
  const first = rest[0];
  if (!first) return null;
  const job = jobOf(first);
  const where =
    first.source.kind === "job"
      ? `${job?.title ?? first.source.jobId} · ${first.source.role}`
      : (first.asker ?? chatTitle(first) ?? "Another chat");
  return (
    <aside
      ref={card}
      style={place}
      aria-label="Approval waiting"
      aria-live="polite"
      className="fixed z-40 flex w-[300px] flex-col gap-2 rounded-xl border border-line-strong bg-surface-overlay px-3.5 py-3 shadow-overlay"
    >
      <div className="flex min-w-0 items-center gap-2 text-[12px]">
        <Badge tone="warning" dot="review">
          Waiting for you
        </Badge>
        <span className="min-w-0 truncate text-text-muted" title={where}>
          {where}
        </span>
      </div>
      <div className="flex min-w-0 items-center gap-2 text-text">
        <Icon
          name={
            first.kind === "command"
              ? "terminal"
              : first.kind === "file"
                ? "file"
                : first.kind === "question"
                  ? "chat"
                  : "tool"
          }
          size={13}
          className="shrink-0"
        />
        <span className="min-w-0 truncate font-mono text-[11px]" title={shortAction(first)}>
          {shortAction(first)}
        </span>
      </div>
      <div className="flex items-center justify-end gap-2">
        {rest.length > 1 && <span className="mr-auto text-[11px] text-text-muted">{`+${rest.length - 1} more`}</span>}
        <Button size="sm" icon="x" onClick={() => void answer(first, { kind: "deny", reason: null }).catch(() => {})}>
          {first.kind === "question" ? "Skip" : "Deny"}
        </Button>
        {first.kind !== "question" && (
          <Button size="sm" variant="primary" icon="eye" onClick={() => setReviewing(first.id)}>
            Review
          </Button>
        )}
      </div>
      <p className="m-0 text-[11px] text-text-muted">
        {first.kind === "question"
          ? first.source.kind === "job"
            ? "A build job asked this. Skip tells it you didn't answer."
            : "Open that chat to answer. Skip tells the agent you didn't."
          : "Review opens the full request. Allow is only offered there."}
      </p>
    </aside>
  );
}

/** Titles of the chats that have requests waiting, read from the chat index when one is new. */
function useChatTitles(pending: ApprovalRequest[]): Record<string, string> {
  const [titles, setTitles] = useState<Record<string, string>>({});
  const missing = pending
    .map((r) => (r.source.kind === "chat" ? r.source.chatId : null))
    .filter((id): id is string => !!id && !(id in titles))
    .join(",");
  useEffect(() => {
    if (!missing) return;
    let alive = true;
    chatsApi
      .listChats()
      .then((index) => {
        if (!alive) return;
        const all = [...index.loose, ...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats))];
        const next: Record<string, string> = {};
        for (const id of missing.split(",")) next[id] = all.find((c) => c.id === id)?.title ?? "New chat";
        setTitles((t) => ({ ...t, ...next }));
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [missing]);
  return titles;
}
