// Home's "Pick up where you left off" (T-165): the newest chats without the build jobs' own, for every
// project or the one picked in the message box. A click opens the chat; the chevron shows where it stopped.
import { useEffect, useId, useState } from "react";
import { chatKey, type ChatSummary } from "../chats/api";
import { api as chatsApi } from "../chats/client";
import { useRunningChatKeys } from "../chats/liveRuns";
import { stripHubNote, stripNextPrompt } from "../chats/nextPrompt";
import { useWorktrees, worktreeFor } from "../chats/worktrees";
import { formatAge } from "../lib/time";
import { useLoaded, type Loaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { Button, Icon, ProviderLogo, SectionHeader, Segmented, StatusDot } from "../ui";
import { lastExchange, plainPreview, sameFolder } from "./home";

const FIRST = 6;
const STEP = 10;

export function RecentChats({
  chats,
  onRetry,
  folder,
  blockedChatIds,
  onOpenChat,
  onNewChatIn,
}: {
  chats: Loaded<ChatSummary[]>;
  onRetry: () => void;
  /** The folder picked in the message box; null for none. */
  folder: string | null;
  blockedChatIds: ReadonlySet<string>;
  onOpenChat: (chat: ChatSummary) => void;
  onNewChatIn: (folder: string) => void;
}) {
  const worktrees = useWorktrees();
  const running = useRunningChatKeys();
  const now = useNow(60_000);
  const [scope, setScope] = useState<"all" | "one">("all");
  const [limit, setLimit] = useState(FIRST);
  const [open, setOpen] = useState<string | null>(null);

  // A chat in its own worktree (T-101) belongs to its repo's project.
  const projectOf = (chat: ChatSummary) => worktreeFor(worktrees, chat.folder)?.repo ?? chat.folder;
  const all = chats.status === "ready" ? chats.value : [];
  const one = folder !== null && scope === "one";
  const list = one ? all.filter((c) => sameFolder(projectOf(c), folder)) : all;

  return (
    <section className="flex flex-col gap-1.5">
      <SectionHeader
        title="Pick up where you left off"
        action={
          folder !== null &&
          all.length > 0 && (
            <Segmented
              size="sm"
              aria-label="Which chats"
              value={one ? "one" : "all"}
              onChange={(v) => {
                setScope(v);
                setLimit(FIRST);
                setOpen(null);
              }}
              options={[
                { value: "all", label: "All projects" },
                { value: "one", label: shorten(folderName(folder)) },
              ]}
            />
          )
        }
      />
      {chats.status === "loading" ? (
        <p className="px-2 py-3 text-[13px] text-text-muted">Reading your chats…</p>
      ) : chats.status === "failed" ? (
        <div className="flex items-center gap-2 px-2 py-2 text-[13px] text-text-muted">
          Couldn't read your chats.
          <Button variant="ghost" size="sm" onClick={onRetry}>
            Try again
          </Button>
        </div>
      ) : list.length === 0 ? (
        <p className="px-2 py-3 text-[13px] text-text-muted">
          {one
            ? `No chats in ${folderName(folder)} yet. Ask below to start one.`
            : "No chats yet. Ask below to start one."}
        </p>
      ) : (
        <>
          <ul className="divide-y divide-line">
            {list.slice(0, limit).map((chat) => {
              const key = chatKey(chat);
              return (
                <ChatRow
                  key={key}
                  chat={chat}
                  project={projectOf(chat)}
                  branch={worktreeFor(worktrees, chat.folder)?.branch ?? null}
                  state={blockedChatIds.has(chat.id) ? "needs" : running.has(key) ? "running" : null}
                  now={now}
                  open={open === key}
                  onToggle={() => setOpen(open === key ? null : key)}
                  onOpen={() => onOpenChat(chat)}
                  onNewChatIn={onNewChatIn}
                />
              );
            })}
          </ul>
          {list.length > FIRST && (
            <div className="flex gap-1 border-t border-line pt-1.5">
              {limit < list.length && (
                <Button variant="ghost" size="sm" className="-ml-0.75" onClick={() => setLimit(limit + STEP)}>
                  Show {Math.min(STEP, list.length - limit)} more
                </Button>
              )}
              {limit > FIRST && (
                <Button
                  variant="ghost"
                  size="sm"
                  className={limit < list.length ? "" : "-ml-0.75"}
                  onClick={() => setLimit(FIRST)}
                >
                  Show fewer
                </Button>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}

/** One chat: its row opens it, the chevron beside it opens the details in place. In a narrow page the
 * project moves under the title, so the title keeps its room. */
function ChatRow({
  chat,
  project,
  branch,
  state,
  now,
  open,
  onToggle,
  onOpen,
  onNewChatIn,
}: {
  chat: ChatSummary;
  project: string | null;
  branch: string | null;
  state: "needs" | "running" | null;
  now: number;
  open: boolean;
  onToggle: () => void;
  onOpen: () => void;
  onNewChatIn: (folder: string) => void;
}) {
  const id = useId();
  return (
    <li className={open ? "bg-surface-sunk" : ""}>
      <div className="flex items-center gap-1 pr-1 transition-colors duration-[120ms] hover:bg-surface-sunk">
        <button
          type="button"
          onClick={onOpen}
          className="grid min-h-10.5 min-w-0 flex-1 cursor-pointer grid-cols-[16px_minmax(0,1fr)_auto] items-center gap-3 rounded-md px-2 py-1.5 text-left text-[13px] outline-none focus-visible:shadow-focus @xl:grid-cols-[16px_minmax(0,1fr)_minmax(0,150px)_84px]"
        >
          <ProviderLogo provider={chat.tool} named />
          <span className="flex min-w-0 flex-col @xl:contents">
            <span className="truncate text-text">{chat.title}</span>
            <span className="sr-only">, </span>
            <span className="truncate text-[12px] text-text-muted">{folderName(project)}</span>
          </span>
          <span className="flex items-center justify-end gap-1.5 text-[12px] whitespace-nowrap">
            <span className="sr-only">, </span>
            {state === "needs" ? (
              <span className="flex items-center gap-1.5 text-warning">
                <Icon name="alert" size={12} />
                Needs you
              </span>
            ) : state === "running" ? (
              <StatusDot status="running" label="Working" />
            ) : (
              <span className="font-mono text-[11px] text-text-muted">{formatAge(chat.updatedMs, now)}</span>
            )}
          </span>
        </button>
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          tooltip="Where it stopped"
          aria-label={`Where it stopped: ${chat.title}`}
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          onClick={onToggle}
          icon={open ? "chev-d" : "chev-r"}
        />
      </div>
      {open && (
        <div id={id} className="pt-0.5 pr-3 pb-3.5 pl-9 text-[12px]">
          <WhereItStopped chat={chat} branch={branch} />
          <div className="mt-3 flex flex-wrap gap-2">
            <Button size="sm" onClick={onOpen}>
              Open chat
            </Button>
            {project && (
              <Button variant="ghost" size="sm" onClick={() => onNewChatIn(project)}>
                New chat in {shorten(folderName(project))}
              </Button>
            )}
          </div>
        </div>
      )}
    </li>
  );
}

/** The last message and answer, read only when the owner opens the row: a long chat's file can be large. */
function WhereItStopped({ chat, branch }: { chat: ChatSummary; branch: string | null }) {
  const [state] = useLoaded(() => chatsApi.loadTranscript(chat.tool, chat.id));
  if (state.status === "loading") return <p className="text-text-muted">Reading the chat…</p>;
  if (state.status === "failed") return <p className="text-text-muted">Couldn't read this chat.</p>;
  const { you, it } = lastExchange(state.value.messages);
  const rows = [
    { label: "You said", text: you && plainPreview(stripHubNote(you)) },
    { label: "It said", text: it && plainPreview(stripNextPrompt(it)) },
  ].filter((r) => r.text);
  if (rows.length === 0) return <p className="text-text-muted">This chat has no messages Central can show here.</p>;
  return (
    <dl className="grid gap-x-3.5 gap-y-1.5 @xl:grid-cols-[72px_minmax(0,1fr)]">
      {rows.map((r) => (
        <div key={r.label} className="@xl:contents">
          <dt className="text-text-muted">{r.label}</dt>
          <dd className="line-clamp-3 break-words text-text-secondary">{r.text}</dd>
        </div>
      ))}
      {branch && (
        <div className="@xl:contents">
          <dt className="text-text-muted">Branch</dt>
          <dd className="truncate font-mono text-[11px] text-text-secondary">{branch}</dd>
        </div>
      )}
    </dl>
  );
}

/** The newest chats, read again whenever the core says they changed. A failed reread keeps the last list. */
export function useRecentChats(load: () => Promise<ChatSummary[]>): [Loaded<ChatSummary[]>, () => void] {
  const [chats, reload] = useLoaded(load);
  const [last, setLast] = useState<ChatSummary[] | null>(null);
  useEffect(() => {
    if (chats.status === "ready") setLast(chats.value);
  }, [chats]);
  useEffect(() => {
    const off = chatsApi.onChatsChanged(reload).catch(() => null);
    return () => void off.then((f) => f?.());
  }, [reload]);
  return [chats.status !== "ready" && last ? { status: "ready", value: last } : chats, reload];
}

function folderName(folder: string | null): string {
  return folder?.split(/[\\/]/).filter(Boolean).pop() ?? "No folder";
}

/** A folder name short enough for a button or a switch. */
const shorten = (name: string) => (name.length > 22 ? `${name.slice(0, 21)}…` : name);
