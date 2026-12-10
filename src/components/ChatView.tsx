import { useEffect, useRef, useState } from "react";
import { IconActivity, IconArrowUp, IconCheck, IconChevronDown, IconPlayerStopFilled, IconShieldCheck, IconTool } from "@tabler/icons-react";
import { api } from "../chats/client";
import type { ChatSummary, PermissionMode, Transcript } from "../chats/api";
import { TOOL_NAME } from "../chats/ProjectsTree";
import { clearItems, onNewChat, saveMode, savedMode, sendMessage, startNewChat, stopReply, useLiveChat, type LiveItem } from "../chats/liveRuns";
import { FolderPicker, NewChatControls, useNewChatPicks } from "./NewChatControls";
import ChatJobCard from "../jobs/ChatJobCard";
import StartJobDialog, { type RosterPresetOption } from "../jobs/StartJobDialog";
import { api as jobsApi } from "../jobs/client";
import type { Job } from "../jobs/api";

const TOOL_CHIP = {
  claudeCode: "text-claude bg-claude-bg",
  antigravity: "text-agy bg-agy-bg",
  codex: "text-codex bg-codex-bg",
} as const;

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
    <main className="flex min-h-0 flex-col bg-page">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-3.5">
        {chat ? (
          <>
            <span className="min-w-0 truncate font-medium">
              {folderName && <span className="font-normal text-fg-muted">{folderName} / </span>}
              {chat.title}
            </span>
            <span className={`shrink-0 rounded-md px-1.5 py-px text-[11px] ${TOOL_CHIP[chat.tool]}`}>{toolName}</span>
            {live.run && <RunningTimer startedAt={live.run.startedAt} />}
          </>
        ) : (
          <>
            <span className="font-medium">New chat</span>
            {live.run && <RunningTimer startedAt={live.run.startedAt} />}
          </>
        )}
        {jobFolder && (
          <button
            type="button"
            onClick={() => setJobDialogOpen(true)}
            className="ml-auto flex h-7 shrink-0 items-center gap-1.5 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-hover"
          >
            <IconActivity size={14} className="text-accent" aria-hidden="true" />
            Start build job
          </button>
        )}
      </header>

      {chat ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          <div className="mx-auto flex max-w-[760px] flex-col gap-3" aria-live="polite">
            {error && <p className="text-danger">{error}</p>}
            {!transcript && !error && !waitingForNew && <p className="text-fg-muted">Loading this chat…</p>}
            {transcript?.truncated && <p className="text-center text-[11px] text-fg-muted">Older messages aren't shown.</p>}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg bg-sunk px-3 py-2 text-fg-2">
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
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          <div className="mx-auto flex max-w-[760px] flex-col gap-3" aria-live="polite">
            {live.items.map((item, i) => (
              <LiveLine key={`new-${i}`} item={item} toolName={TOOL_NAME[newChat.picks.tool]} />
            ))}
            <div ref={end} />
          </div>
        </div>
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-1 px-6 text-center">
          <p className="font-[family-name:var(--font-voice)] text-[18px]">What are we building?</p>
          <p className="text-fg-muted">Pick a model (and optionally a folder), then ask.</p>
        </div>
      )}

      <div className="px-3.5 pb-3">
        {note && (
          <p className="pb-1.5 text-[12px] text-fg-muted" role="status">
            {note}
          </p>
        )}
        {transcript && !transcript.canContinue ? (
          <p className="rounded-xl border border-line-strong bg-raised px-3 py-2.5 text-fg-2" role="note">
            {transcript.tool === "antigravity"
              ? "This chat was started in the Antigravity app, and the Antigravity CLI can only continue its own chats. Continue it in Antigravity."
              : `Replying in ${toolName} chats from the hub isn't available yet. Continue it in ${toolName}.`}
          </p>
        ) : (
        <div className="rounded-xl border border-line-strong bg-raised px-2.5 py-2">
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
            className="w-full resize-none bg-transparent px-0.5 text-[14px] outline-none placeholder:text-fg-muted"
          />
          <div className="flex items-center gap-1">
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
                  <span className="min-w-0 truncate px-1 text-[11px] text-fg-muted" title={chat.folder}>
                    Runs in <span className="font-[family-name:var(--font-mono)]">{chat.folder}</span>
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
                <span className="px-1 text-[11px] text-fg-muted tabular-nums">{formatTokens(live.run.outputTokens)}</span>
                <button
                  className="rounded-lg border border-line-strong p-1.5 text-fg hover:bg-hover"
                  aria-label="Stop"
                  title="Stop"
                  onClick={() => stopReply(stopKey)}
                >
                  <IconPlayerStopFilled size={16} aria-hidden="true" />
                </button>
              </>
            ) : (
              <button className="rounded-lg bg-primary p-1.5 text-on-primary" aria-label="Send" onClick={chat ? send : start}>
                <IconArrowUp size={16} aria-hidden="true" />
              </button>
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
  return <div className="max-w-[80%] self-end whitespace-pre-wrap rounded-xl bg-bubble px-3 py-2 text-[14px]">{text}</div>;
}

function Reply({ text }: { text: string }) {
  return <div className="font-[family-name:var(--font-voice)] text-[14px] leading-[1.6] whitespace-pre-wrap">{text}</div>;
}

function ToolLine({ tool, detail, refused }: { tool: string; detail?: string; refused?: boolean }) {
  return (
    <div className="flex min-w-0 items-center gap-1.5 font-[family-name:var(--font-mono)] text-[11px] text-fg-muted">
      <IconTool size={14} aria-hidden="true" className="shrink-0" />
      <span className="shrink-0">{refused ? `Refused: ${tool}` : tool}</span>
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
      return <p className="text-[13px] text-fg-2">Stopped. Everything {toolName} started for this reply was closed.</p>;
    case "failed":
      return (
        <p className="text-[13px] text-danger">
          Failed: {item.error.replace(/\.$/, "")}. <span className="text-fg-2">Send the message again to retry.</span>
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
    <span className="flex shrink-0 items-center gap-1.5 text-[11px] text-fg-muted tabular-nums" role="status">
      <span className="run-dot h-[7px] w-[7px] rounded-full bg-accent" aria-hidden="true" />
      Running {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
    </span>
  );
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
        className="flex items-center gap-1 rounded-lg px-2 py-1 text-[12px] text-fg-2 hover:bg-hover"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <IconShieldCheck size={16} aria-hidden="true" />
        {current.label}
        <IconChevronDown size={14} aria-hidden="true" />
      </button>
      {open && (
        <div
          role="menu"
          className="absolute bottom-full left-0 z-10 mb-1 w-72 rounded-lg border border-line-strong bg-raised p-1 shadow-[0_8px_24px_rgb(0_0_0/.12)]"
        >
          <p className="px-2 pt-1 pb-1.5 text-[11px] text-fg-muted">What the agent may do without asking</p>
          {MODES.map((m) => (
            <button
              key={m.mode}
              role="menuitemradio"
              aria-checked={m.mode === mode}
              className="flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover"
              onClick={() => {
                onChange(m.mode);
                setOpen(false);
              }}
            >
              <IconCheck size={14} aria-hidden="true" className={`mt-0.5 shrink-0 ${m.mode === mode ? "" : "invisible"}`} />
              <span>
                <span className="block text-[13px]">{m.label}</span>
                <span className="block text-[11px] text-fg-muted">{m.hint}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
