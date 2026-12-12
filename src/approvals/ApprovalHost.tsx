// Shows the approval requests (T-065): a modal for the chat in view (mockup a, b, d), and a card
// docked bottom right for job workers and other chats (c, g) with the queue count. The card has
// Deny and Review only: the owner allows after seeing the full request. Mounted once by App.
import { useEffect, useState } from "react";
import type { Job } from "../jobs/api";
import { api as chatsApi } from "../chats/client";
import { Badge, Button, Icon } from "../ui";
import type { ApprovalRequest } from "./api";
import { ApprovalDialog } from "./ApprovalDialog";
import { shortAction } from "./describe";
import { answer, setChatInView, useApprovals } from "./store";

export function ApprovalHost({ chatInView, jobs }: { chatInView: string | null; jobs: Job[] }) {
  const { pending } = useApprovals();
  const [reviewing, setReviewing] = useState<string | null>(null);
  const titles = useChatTitles(pending);

  useEffect(() => setChatInView(chatInView), [chatInView]);

  const inView = (r: ApprovalRequest) =>
    r.source.kind === "chat" &&
    ((chatInView !== null && r.source.chatId === chatInView) ||
      // Dev mocks shown with no chat open stand for the chat in view.
      (r.id.startsWith("mock-") && r.source.chatId === null));
  const modal = pending.find((r) => r.id === reviewing) ?? pending.find(inView) ?? null;
  const rest = pending.filter((r) => r !== modal);

  const jobOf = (r: ApprovalRequest) =>
    r.source.kind === "job" ? jobs.find((j) => j.id === (r.source as { jobId: string }).jobId) : undefined;
  const chatTitle = (r: ApprovalRequest) =>
    r.source.kind === "chat" && r.source.chatId ? titles[r.source.chatId] : undefined;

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
      : (chatTitle(first) ?? "Another chat");
  return (
    <aside
      aria-label="Approval waiting"
      aria-live="polite"
      className="fixed right-4 bottom-4 z-40 flex w-[300px] flex-col gap-2 rounded-xl border border-line-strong bg-surface-overlay px-3.5 py-3 shadow-overlay"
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
          name={first.kind === "command" ? "terminal" : first.kind === "file" ? "file" : "tool"}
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
          Deny
        </Button>
        <Button size="sm" variant="primary" icon="eye" onClick={() => setReviewing(first.id)}>
          Review
        </Button>
      </div>
      <p className="m-0 text-[11px] text-text-muted">Review opens the full request. Allow is only offered there.</p>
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
