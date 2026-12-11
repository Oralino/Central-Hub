import { useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { ChatSummary, PermissionMode, Transcript } from "../chats/api";
import { TOOL_NAME } from "../chats/ProjectsTree";
import { clearItems, onNewChat, saveMode, savedMode, sendMessage, startNewChat, stopReply, useLiveChat, type LiveItem } from "../chats/liveRuns";
import { FolderPicker, NewChatControls, useNewChatPicks } from "./NewChatControls";
import ChatJobCard from "../jobs/ChatJobCard";
import StartJobDialog, { type RosterPresetOption } from "../jobs/StartJobDialog";
import { api as jobsApi } from "../jobs/client";
import type { Job } from "../jobs/api";
import { Badge, Button, Icon, LogoMark, ProviderMark, type IconName } from "../ui";

const MODES: { mode: PermissionMode; label: string; hint: string }[] = [
  { mode: "ask", label: "Ask first", hint: "Edits and commands are refused and listed" },
  { mode: "acceptEdits", label: "Accept edits", hint: "File edits yes, risky commands refused" },
  { mode: "plan", label: "Plan only", hint: "Reads and plans, changes nothing" },
];

// Main chat screen from DESIGN.md "Chat (home)". With `chat` set it shows an imported chat's
// history (T-009) and continues it from the hub (T-010): replies stream in from the tool's
// CLI through liveRuns, with Stop, a running timer and a per-chat permission picker.
// With no chat it starts a new one (T-011): model, thinking, permission and folder pickers;
// the reply streams under a temporary key until the tool reports the chat id, then App
// switches to that chat (`isNew` until its first reply ends and the index has it).
export default function ChatView({
  chat,
  defaultFolder,
  onOpenChat,
  jobs = [],
  rosters,
  projectFolders = [],
  onOpenJob,
  onJobStarted,
}: {
  chat: ChatSummary | null;
  defaultFolder: string | null;
  onOpenChat: (chat: ChatSummary) => void;
  jobs?: Job[];
  rosters?: RosterPresetOption[];
  projectFolders?: string[];
  onOpenJob?: (jobId: string, startedJob?: Job) => void;
  onJobStarted?: (startedJob: Job) => void;
}) {
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<PermissionMode>("acceptEdits");
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const pendingKeyRef = useRef<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [jobDialogOpen, setJobDialogOpen] = useState(false);
  const [cancellingJobIds, setCancellingJobIds] = useState<Set<string>>(() => new Set());
  const [jobActionError, setJobActionError] = useState<string | null>(null);
  const activeChatKeyRef = useRef<string | null>(null);
  activeChatKeyRef.current = chat ? `${chat.tool}:${chat.id}` : null;
  const newChat = useNewChatPicks(defaultFolder);
  const live = useLiveChat(chat ?? pendingKey);
  const running = live.run !== null;
  // A chat the hub just started isn't in the index until its first reply finishes.
  const waitingForNew = !!chat?.isNew && live.doneCount === 0;
  const end = useRef<HTMLDivElement>(null);
  const jobFolder = chat ? chat.folder : newChat.picks.folder;
  const chatJobs = chat
    ? jobs
        .filter((j) => j.chatId === chat.id)
        .sort((a, b) => toTimestampMs(a.createdAt) - toTimestampMs(b.createdAt))
    : [];

  // Loads the history on open, and again after a Claude Code reply finishes (the session
  // file then holds it). A loaded Claude Code history replaces the live copy unless a reply
  // is still running; Antigravity history can't be read, so its live items stay.
  // `live` is this chat's state, so doneCount changes only when this chat's reply ends.
  useEffect(() => {
    if (!chat) {
      setTranscript(null);
      return;
    }
    if (waitingForNew) return;
    let alive = true;
    api
      .loadTranscript(chat.tool, chat.id)
      .then((t) => {
        if (!alive) return;
        setTranscript(t);
        setError(null);
        if (chat.tool === "claudeCode") clearItems(chat);
      })
      .catch((e) => alive && setError(typeof e === "string" ? e : "Couldn't load this chat."));
    return () => {
      alive = false;
    };
  }, [chat, live.doneCount, waitingForNew]);

  useEffect(() => {
    setTranscript(null);
    setError(null);
    setDraft("");
    setNote(null);
    setJobDialogOpen(false);
    setJobActionError(null);
    pendingKeyRef.current = null;
    setPendingKey(null);
    if (chat) setMode(savedMode(chat));
  }, [chat]);

  useEffect(
    () =>
      onNewChat((oldKey, created) => {
        if (pendingKeyRef.current === oldKey) onOpenChat(created);
      }),
    [onOpenChat],
  );

  // Braces matter: newer Chromium returns a Promise from scrollIntoView, and React treats an
  // effect's return value as its cleanup.
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [transcript, live.items, chatJobs.length]);

  const handleCancelJob = async (jobId: string) => {
    if (cancellingJobIds.has(jobId)) return;
    const chatKeyAtStart = activeChatKeyRef.current;
    setCancellingJobIds((prev) => new Set(prev).add(jobId));
    setJobActionError(null);
    try {
      await jobsApi.cancelJob(jobId);
    } catch (err) {
      if (activeChatKeyRef.current === chatKeyAtStart) {
        setJobActionError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setCancellingJobIds((prev) => {
        const next = new Set(prev);
        next.delete(jobId);
        return next;
      });
    }
  };

  const folderName = chat?.folder?.split("\\").filter(Boolean).pop();
  const toolName = chat ? TOOL_NAME[chat.tool] : "";

  const send = () => {
    if (!chat || running || !draft.trim()) return;
    void sendMessage(chat, draft, mode);
    setDraft("");
  };

  const start = () => {
    if (running || !draft.trim()) return;
    const { picks, family, effort } = newChat;
    if (!family) return setNote("Pick a model first.");
    setNote(null);
    const key = startNewChat(picks.tool, picks.model, effort, picks.folder, draft, mode);
    pendingKeyRef.current = key;
    setPendingKey(key);
    setDraft("");
  };
  const stopKey = chat ?? pendingKey;

  return (
    <main className="flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-6">
        <div className="flex min-w-0 flex-col">
          <span className="truncate text-[15px] font-semibold tracking-[-.01em] text-text">{chat ? chat.title : "New chat"}</span>
          {chat && (folderName || chat.folder) && (
            <span className="truncate text-[12px] text-text-muted">
              {folderName}
              {chat.folder && <span className="font-mono text-[11px]"> / {chat.folder}</span>}
            </span>
          )}
        </div>
        <div className="ml-auto flex shrink-0 items-center gap-2.5">
          {chat && (
            <span className="inline-flex h-7 items-center gap-2 rounded-md border border-line bg-surface-card pr-2.5 pl-1 text-[12px] text-text-secondary">
              <ProviderMark provider={chat.tool} size="sm" />
              {toolName}
            </span>
          )}
          {live.run && <RunningTimer startedAt={live.run.startedAt} />}
          {jobFolder && (
            <Button size="sm" icon="jobs" onClick={() => setJobDialogOpen(true)}>
              Start build job
            </Button>
          )}
        </div>
      </header>

      {chat ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
          <div className="mx-auto flex max-w-[760px] flex-col gap-4" aria-live="polite">
            {error && <p className="text-danger">{error}</p>}
            {!transcript && !error && !waitingForNew && <p className="text-text-muted">Loading this chat…</p>}
            {transcript?.truncated && <p className="text-center font-mono text-[11px] text-text-muted">Older messages aren't shown.</p>}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg border border-line bg-surface-card px-3.5 py-2.5 text-text-tertiary">
                Earlier messages of this chat stay in {toolName}; the hub can't read them.
                {transcript.canContinue && " New replies show here."}
              </p>
            )}
            {transcript?.messages.map((m, i) =>
              m.role === "user" ? (
                <UserBubble key={i} text={m.text} />
              ) : m.role === "assistant" ? (
                <Reply key={i} text={m.text} />
              ) : (
                <ToolLine key={i} tool={m.text} />
              ),
            )}
            {live.items.map((item, i) => (
              <LiveLine key={`live-${i}`} item={item} toolName={toolName} />
            ))}
            {jobActionError && <p className="text-danger">{jobActionError}</p>}
            {chatJobs.map((job) => (
              <ChatJobCard
                key={job.id}
                job={job}
                onOpenJob={(id) => onOpenJob?.(id)}
                onCancel={handleCancelJob}
                cancelling={cancellingJobIds.has(job.id)}
              />
            ))}
            <div ref={end} />
          </div>
        </div>
      ) : pendingKey ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
          <div className="mx-auto flex max-w-[760px] flex-col gap-4" aria-live="polite">
            {live.items.map((item, i) => (
              <LiveLine key={`new-${i}`} item={item} toolName={TOOL_NAME[newChat.picks.tool]} />
            ))}
            <div ref={end} />
          </div>
        </div>
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-4 px-6 text-center">
          <LogoMark size={44} />
          <div className="flex flex-col gap-1.5">
            <p className="font-voice text-[26px] leading-tight text-text">What are we building?</p>
            <p className="text-text-tertiary">Pick a model (and optionally a folder), then ask.</p>
          </div>
        </div>
      )}

      <div className="mx-auto w-full max-w-[840px] px-6 pb-5">
        {note && (
          <p className="pb-1.5 text-[12px] text-text-muted" role="status">
            {note}
          </p>
        )}
        {transcript && !transcript.canContinue ? (
          <p className="rounded-xl border border-line-strong bg-surface-card px-4 py-3 text-text-tertiary" role="note">
            {transcript.tool === "antigravity"
              ? "This chat was started in the Antigravity app, and the Antigravity CLI can only continue its own chats. Continue it in Antigravity."
              : `Replying in ${toolName} chats from the hub isn't available yet. Continue it in ${toolName}.`}
          </p>
        ) : (
        <div className="rounded-xl border border-line-strong bg-surface-card px-3 pt-3 pb-2.5 transition-[border-color,box-shadow] duration-[120ms] focus-within:border-accent focus-within:shadow-focus">
          <textarea
            rows={2}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                if (chat) send();
                else start();
              }
            }}
            placeholder={chat ? `Reply in this ${toolName} chat` : "Reply to your assistant"}
            aria-label={chat ? `Reply in this ${toolName} chat` : "Reply to your assistant"}
            className="w-full resize-none bg-transparent px-1 text-[14px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none"
          />
          <div className="mt-1.5 flex items-center gap-1">
            {chat ? (
              <>
                <PermissionPicker
                  mode={mode}
                  onChange={(m) => {
                    setMode(m);
                    saveMode(chat, m);
                  }}
                />
                {chat.folder && (
                  <span className="min-w-0 truncate px-1 text-[11px] text-text-muted" title={chat.folder}>
                    Runs in <span className="font-mono">{chat.folder}</span>
                  </span>
                )}
              </>
            ) : (
              <>
                <NewChatControls {...newChat} />
                <PermissionPicker mode={mode} onChange={setMode} />
                <FolderPicker folder={newChat.picks.folder} onChange={(f) => newChat.setPicks((p) => ({ ...p, folder: f }))} />
              </>
            )}
            <div className="flex-1" />
            {stopKey && live.run ? (
              <>
                <span className="px-1.5 font-mono text-[11px] text-text-muted tabular-nums">{formatTokens(live.run.outputTokens)}</span>
                <Button size="sm" icon="stop" onClick={() => stopReply(stopKey)}>
                  Stop
                </Button>
              </>
            ) : (
              <Button
                variant="primary"
                iconOnly
                icon="send"
                aria-label="Send"
                title="Send (Enter)"
                disabled={!draft.trim()}
                onClick={chat ? send : start}
              />
            )}
          </div>
        </div>
        )}
      </div>
      <StartJobDialog
        open={jobDialogOpen}
        onClose={() => setJobDialogOpen(false)}
        onStarted={(job) => {
          setJobDialogOpen(false);
          if (chat) onJobStarted?.(job);
          else onOpenJob?.(job.id, job);
        }}
        projectFolders={projectFolders}
        defaultFolder={jobFolder}
        chatId={chat?.id ?? null}
        rosters={rosters}
      />
    </main>
  );
}

function UserBubble({ text }: { text: string }) {
  return (
    <div className="max-w-[80%] self-end rounded-xl border border-line-strong bg-surface-raised px-4 py-2.5 text-[14px] whitespace-pre-wrap text-text">
      {text}
    </div>
  );
}

function Reply({ text }: { text: string }) {
  return <div className="font-voice text-[16px] leading-[1.65] whitespace-pre-wrap text-text">{text}</div>;
}

function ToolLine({ tool, detail, refused }: { tool: string; detail?: string; refused?: boolean }) {
  return (
    <div className={`flex min-w-0 items-center gap-2 font-mono text-[12px] ${refused ? "text-warning" : "text-text-muted"}`}>
      <Icon name={refused ? "alert" : toolIcon(tool)} size={13} className="shrink-0" />
      <span className={`shrink-0 ${refused ? "" : "text-text-secondary"}`}>{refused ? `Refused: ${tool}` : tool}</span>
      {detail && <span className="min-w-0 truncate" title={detail}>{detail}</span>}
    </div>
  );
}

function LiveLine({ item, toolName }: { item: LiveItem; toolName: string }) {
  switch (item.kind) {
    case "user":
      return <UserBubble text={item.text} />;
    case "text":
      return <Reply text={item.text} />;
    case "tool":
      return <ToolLine tool={item.tool} detail={item.detail} />;
    case "refused":
      return <ToolLine tool={item.tool} detail={item.detail} refused />;
    case "stopped":
      return <p className="text-[13px] text-text-tertiary">Stopped. Everything {toolName} started for this reply was closed.</p>;
    case "failed":
      return (
        <p className="text-[13px] text-danger">
          Failed: {item.error.replace(/\.$/, "")}. <span className="text-text-tertiary">Send the message again to retry.</span>
        </p>
      );
  }
}

/** Running dot and elapsed time beside the tool chip while a reply runs. */
function RunningTimer({ startedAt }: { startedAt: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  return (
    <span role="status">
      <Badge tone="accent" dot="running" mono>
        Running {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </Badge>
    </span>
  );
}

// Icon for a tool call line, by the tool's name (Read, Edit, Bash, start_job ...).
function toolIcon(tool: string): IconName {
  const t = tool.toLowerCase();
  if (t.includes("read") || t.includes("view")) return "file";
  if (t.includes("edit") || t.includes("write")) return "file";
  if (t.includes("grep") || t.includes("search") || t.includes("glob") || t.includes("find")) return "search";
  if (t.includes("bash") || t.includes("command") || t.includes("shell")) return "terminal";
  if (t.includes("job") || t.includes("task")) return "jobs";
  if (t.includes("web") || t.includes("fetch")) return "cloud";
  return "tool";
}

function toTimestampMs(v: string | number): number {
  const trimmed = typeof v === "string" ? v.trim() : "";
  const n = typeof v === "number" ? v : /^\d+$/.test(trimmed) ? Number(trimmed) : Date.parse(trimmed);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return n < 1e12 ? n * 1000 : n;
}

function formatTokens(n: number) {
  if (n < 1000) return `${n} tokens`;
  return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0)}k tokens`;
}

function PermissionPicker({ mode, onChange }: { mode: PermissionMode; onChange: (m: PermissionMode) => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => box.current && !box.current.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);
  const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
  return (
    <div className="relative shrink-0" ref={box} onKeyDown={(e) => e.key === "Escape" && setOpen(false)}>
      <button
        className="flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] text-text-secondary hover:bg-surface-raised hover:text-text"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="shield" size={14} />
        {current.label}
        <Icon name="chev-d" size={12} className="text-text-muted" />
      </button>
      {open && (
        <div
          role="menu"
          className="absolute bottom-full left-0 z-10 mb-1.5 w-72 rounded-lg border border-line-strong bg-surface-overlay p-1 shadow-overlay"
        >
          <p className="px-2 pt-1.5 pb-1.5 text-[11px] text-text-muted">What the agent may do without asking</p>
          {MODES.map((m) => (
            <button
              key={m.mode}
              role="menuitemradio"
              aria-checked={m.mode === mode}
              className="flex w-full items-start gap-2 rounded-sm px-2 py-1.5 text-left text-text-secondary hover:bg-surface-raised hover:text-text"
              onClick={() => {
                onChange(m.mode);
                setOpen(false);
              }}
            >
              <Icon name="check" size={14} className={`mt-0.5 shrink-0 ${m.mode === mode ? "" : "invisible"}`} />
              <span>
                <span className="block text-[13px]">{m.label}</span>
                <span className="block text-[11px] text-text-muted">{m.hint}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
