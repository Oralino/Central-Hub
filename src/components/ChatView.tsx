import { useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { ChatSummary, LocalSourceId, PermissionMode, Transcript } from "../chats/api";
import { TOOL_NAME } from "../chats/ProjectsTree";
import {
  clearItems,
  onNewChat,
  saveMode,
  savedMode,
  sendMessage,
  startNewChat,
  stopReply,
  useLiveChat,
  type LiveItem,
} from "../chats/liveRuns";
import { FolderPicker, NewChatControls, useNewChatPicks } from "./NewChatControls";
import { localModelOf, type LocalModel } from "./ThisComputerCard";
import { api as strataApi } from "../strata/client";
import { api as systemApi } from "../system/client";
import { openStrataLoad, setOllamaLoaded } from "../system/localLoad";
import { HomeOverview } from "../home/HomeOverview";
import ChatJobCard from "../jobs/ChatJobCard";
import StartJobDialog, { type RosterPresetOption } from "../jobs/StartJobDialog";
import { api as jobsApi } from "../jobs/client";
import type { Job } from "../jobs/api";
import { formatTokens } from "../lib/format";
import { toTimestampMs } from "../lib/time";
import {
  Badge,
  Button,
  Dialog,
  Icon,
  Markdown,
  Menu,
  MenuButton,
  MenuItem,
  MenuNote,
  ProviderMark,
  type IconName,
} from "../ui";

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
  onPickedLocal,
}: {
  chat: ChatSummary | null;
  defaultFolder: string | null;
  onOpenChat: (chat: ChatSummary) => void;
  jobs?: Job[];
  rosters?: RosterPresetOption[];
  projectFolders?: string[];
  onOpenJob?: (jobId: string, startedJob?: Job) => void;
  onJobStarted?: (startedJob: Job) => void;
  /** The new-chat picker's Local · API model, for the context panel's "This computer" card
   * (T-039); null when another kind of model is picked or an existing chat is open. */
  onPickedLocal?: (local: { source: LocalSourceId; model: string } | null) => void;
}) {
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<PermissionMode>("acceptEdits");
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const pendingKeyRef = useRef<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [jobDialogOpen, setJobDialogOpen] = useState(false);
  // T-024: copying an Antigravity app chat for the CLI, after the owner confirms.
  const [copyOpen, setCopyOpen] = useState(false);
  const [copying, setCopying] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  const [cancellingJobIds, setCancellingJobIds] = useState<Set<string>>(() => new Set());
  const [jobActionError, setJobActionError] = useState<string | null>(null);
  const activeChatKeyRef = useRef<string | null>(null);
  activeChatKeyRef.current = chat ? `${chat.tool}:${chat.id}` : null;
  const newChat = useNewChatPicks(defaultFolder);
  // T-039: the picker's Local · API model goes up to App for the context panel. A chat the
  // hub just started (`isNew`) has no sidebar tag yet, so its picks still stand for it.
  const pickedSource = !chat || chat.isNew ? newChat.picks.source : null;
  const pickedModel = pickedSource && newChat.family ? newChat.picks.model : null;
  useEffect(() => {
    onPickedLocal?.(pickedSource && pickedModel ? { source: pickedSource, model: pickedModel } : null);
  }, [onPickedLocal, pickedSource, pickedModel]);
  const live = useLiveChat(chat ?? pendingKey);
  const running = live.run !== null;
  // A chat the hub just started isn't in the index until its first reply finishes.
  const waitingForNew = !!chat?.isNew && live.doneCount === 0;
  const end = useRef<HTMLDivElement>(null);
  const jobFolder = chat ? chat.folder : newChat.picks.folder;
  const chatJobs = chat
    ? jobs.filter((j) => j.chatId === chat.id).sort((a, b) => toTimestampMs(a.createdAt) - toTimestampMs(b.createdAt))
    : [];

  // Loads the history on open, and again after a Claude Code reply finishes (the session
  // file then holds it). A loaded Claude Code history replaces the live copy unless a reply
  // is still running. Antigravity history is decoded too (T-024), so the same goes for it
  // whenever its file could be read.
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
        // agy writes the reply to its file as it ends; clear only once the file shows it.
        if (
          chat.tool === "claudeCode" ||
          chat.tool === "hub" ||
          (t.historyAvailable && t.messages[t.messages.length - 1]?.role === "assistant")
        )
          clearItems(chat);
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
    setCopyOpen(false);
    setCopyError(null);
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

  /**
   * T-041: before a message goes to a model on this PC. Ollama: if it isn't in memory, start
   * loading it so the card's switch shows the progress, and send (the reply waits for the
   * load). Strata: if it isn't serving, open its Load form and keep the message; false means
   * don't send yet.
   */
  const readyToSend = async (local: LocalModel | null): Promise<boolean> => {
    if (local?.source === "strata") {
      // If the runs can't be read, send anyway: start_chat refuses a model Strata isn't serving.
      const runs = await strataApi.strataRuns().catch(() => null);
      if (!runs || runs.some((r) => r.id === local.model && r.state === "ready")) return true;
      openStrataLoad(local.model);
      setNote("Load the model first. Your message stays here; send it once the model is loaded.");
      return false;
    }
    if (local?.source === "ollama") {
      const loaded = await systemApi.ollamaLoaded(local.model).catch(() => null);
      if (loaded === false) {
        const model = local.model;
        void setOllamaLoaded(model, true).catch((e: unknown) =>
          setNote(`Ollama couldn't load ${model}: ${e instanceof Error ? e.message : String(e)}`),
        );
      }
    }
    return true;
  };

  // Set while Send checks the model, so a second Enter can't send the same message twice.
  const sendingRef = useRef(false);
  /** Sends `text` once the model is ready; clears the box only if it still holds that text. */
  const sendChecked = async (local: LocalModel | null, go: (text: string) => void) => {
    if (sendingRef.current) return;
    sendingRef.current = true;
    const text = draft;
    try {
      if (!(await readyToSend(local))) return;
      setNote(null);
      go(text);
      setDraft((d) => (d === text ? "" : d));
    } finally {
      sendingRef.current = false;
    }
  };

  const send = async () => {
    if (!chat || running || !draft.trim()) return;
    await sendChecked(localModelOf(chat.via), (text) => void sendMessage(chat, text, mode));
  };

  const start = async () => {
    if (running || !draft.trim()) return;
    const { picks, family, effort } = newChat;
    if (!family) return setNote("Pick a model first.");
    const { source, engine } = newChat;
    const local = source && engine ? { source: source.id, engine } : null;
    await sendChecked(source ? { source: source.id, model: picks.model } : null, (text) => {
      const key = startNewChat(picks.tool, picks.model, local ? null : effort, picks.folder, text, mode, local);
      pendingKeyRef.current = key;
      setPendingKey(key);
    });
  };
  const stopKey = chat ?? pendingKey;

  return (
    <main data-area="chat" className="flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-6">
        <div className="flex min-w-0 flex-col">
          <span className="truncate text-title text-text">{chat ? chat.title : "New chat"}</span>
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
            {transcript?.truncated && (
              <p className="text-center font-mono text-[11px] text-text-muted">Older messages aren't shown.</p>
            )}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg border border-line bg-surface-card px-3.5 py-2.5 text-text-tertiary">
                Earlier messages of this chat stay in {toolName}; the hub can't read them.
                {transcript.canContinue && " New replies show here."}
              </p>
            )}
            {/* Only the conversation's text is shown; tool steps are left out (T-026). */}
            {transcript?.messages.map((m, i) =>
              m.role === "user" ? (
                <UserBubble key={i} text={m.text} />
              ) : m.role === "assistant" ? (
                <Reply key={i} text={m.text} />
              ) : null,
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
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
          <HomeOverview jobs={jobs} onOpenChat={onOpenChat} />
        </div>
      )}

      <div className="mx-auto w-full max-w-[840px] px-6 pb-5">
        {note && (
          <p className="pb-1.5 text-[12px] text-text-muted" role="status">
            {note}
          </p>
        )}
        {transcript && !transcript.canContinue && transcript.tool === "antigravity" ? (
          <div
            className="flex items-center gap-3 rounded-xl border border-line-strong bg-surface-card px-4 py-3 text-text-tertiary"
            role="note"
          >
            <span className="flex-1">
              This chat was started in the Antigravity app. To reply here, the hub continues a copy of it.
              {copyError && <span className="mt-1 block text-danger">{copyError}</span>}
            </span>
            <Button
              size="sm"
              onClick={() => {
                setCopyError(null);
                setCopyOpen(true);
              }}
            >
              Continue a copy in the hub
            </Button>
          </div>
        ) : transcript && !transcript.canContinue ? (
          <p className="rounded-xl border border-line-strong bg-surface-card px-4 py-3 text-text-tertiary" role="note">
            {`Replying in ${toolName} chats from the hub isn't available yet. Continue it in ${toolName}.`}
          </p>
        ) : (
          <div className="rounded-xl border border-line-strong bg-surface-card px-3 pt-3 pb-2.5 transition-[border-color,box-shadow] duration-[120ms] focus-within:border-accent focus-within:shadow-focus">
            <textarea
              rows={2}
              value={draft}
              onChange={(e) => {
                setDraft(e.target.value);
                setNote(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void (chat ? send() : start());
                }
              }}
              placeholder={chat ? `Reply in this ${toolName} chat` : "Reply to your assistant"}
              aria-label={chat ? `Reply in this ${toolName} chat` : "Reply to your assistant"}
              className="w-full resize-none bg-transparent px-1 text-[14px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none"
            />
            <div className="mt-1.5 flex items-center gap-1">
              {chat ? (
                <>
                  {/* A Hub chat is plain text, so there is nothing to permit (T-035). */}
                  {chat.tool !== "hub" && (
                    <PermissionPicker
                      mode={mode}
                      onChange={(m) => {
                        setMode(m);
                        saveMode(chat, m);
                      }}
                    />
                  )}
                  {chat.folder && (
                    <span className="min-w-0 truncate px-1 text-[11px] text-text-muted" title={chat.folder}>
                      {chat.tool === "hub" ? "Filed under" : "Runs in"} <span className="font-mono">{chat.folder}</span>
                    </span>
                  )}
                </>
              ) : (
                <>
                  <NewChatControls {...newChat} />
                  {/* Plain chat has no tools, so nothing to permit (T-033). */}
                  {newChat.engine !== "plain" && <PermissionPicker mode={mode} onChange={setMode} />}
                  <FolderPicker
                    folder={newChat.picks.folder}
                    onChange={(f) => newChat.setPicks((p) => ({ ...p, folder: f }))}
                  />
                </>
              )}
              <div className="flex-1" />
              {stopKey && live.run ? (
                <>
                  <span className="px-1.5 font-mono text-[11px] text-text-muted tabular-nums">
                    {formatTokens(live.run.outputTokens)} tokens
                  </span>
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
                  onClick={() => void (chat ? send() : start())}
                />
              )}
            </div>
          </div>
        )}
      </div>
      <Dialog
        open={copyOpen}
        onClose={() => setCopyOpen(false)}
        closeDisabled={copying}
        title="Continue a copy in the hub?"
        description="The hub copies this chat into the Antigravity CLI's chats folder so it can reply in it, with the full history. The chat in the Antigravity app stays as it is, and replies sent here go to the copy only."
        onSubmit={() => {
          if (!transcript || copying) return;
          const id = transcript.id;
          // The owner may open another chat while the copy runs: only update this one.
          const stillHere = () => activeChatKeyRef.current === `antigravity:${id}`;
          setCopying(true);
          api
            .copyAntigravityChat(id)
            .then((t) => {
              if (stillHere()) setTranscript(t);
            })
            .catch((e) => {
              if (stillHere()) setCopyError(typeof e === "string" ? e : "Couldn't copy this chat.");
            })
            .finally(() => {
              setCopying(false);
              setCopyOpen(false);
            });
        }}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCopyOpen(false)} disabled={copying}>
              Cancel
            </Button>
            <Button variant="primary" type="submit" busy={copying}>
              Copy and continue
            </Button>
          </>
        }
      />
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

/** An agent's reply, rendered as Markdown (T-026) in the serif voice. */
function Reply({ text }: { text: string }) {
  return <Markdown text={text} className="font-voice text-[16px] leading-[1.65] text-text" />;
}

function ToolLine({ tool, detail, refused }: { tool: string; detail?: string; refused?: boolean }) {
  return (
    <div
      className={`flex min-w-0 items-center gap-2 font-mono text-[12px] ${refused ? "text-warning" : "text-text-muted"}`}
    >
      <Icon name={refused ? "alert" : toolIcon(tool)} size={13} className="shrink-0" />
      <span className={`shrink-0 ${refused ? "" : "text-text-secondary"}`}>{refused ? `Refused: ${tool}` : tool}</span>
      {detail && (
        <span className="min-w-0 truncate" title={detail}>
          {detail}
        </span>
      )}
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
      // Tool steps aren't shown (T-026); refusals still are, since the owner must act on them.
      return null;
    case "refused":
      return <ToolLine tool={item.tool} detail={item.detail} refused />;
    case "stopped":
      return (
        <p className="text-[13px] text-text-tertiary">
          Stopped. Everything {toolName} started for this reply was closed.
        </p>
      );
    case "failed":
      return (
        <p className="text-[13px] text-danger">
          Failed: {item.error.replace(/\.$/, "")}.{" "}
          <span className="text-text-tertiary">Send the message again to retry.</span>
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
// Picks an icon for a tool from the words providers use in its name; first match wins.
const TOOL_ICONS: [words: string[], icon: IconName][] = [
  [["read", "view", "edit", "write"], "file"],
  [["grep", "search", "glob", "find"], "search"],
  [["bash", "command", "shell"], "terminal"],
  [["job", "task"], "jobs"],
  [["web", "fetch"], "cloud"],
];

function toolIcon(tool: string): IconName {
  const name = tool.toLowerCase();
  return TOOL_ICONS.find(([words]) => words.some((w) => name.includes(w)))?.[1] ?? "tool";
}

function PermissionPicker({ mode, onChange }: { mode: PermissionMode; onChange: (m: PermissionMode) => void }) {
  const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
  return (
    <Menu
      label="Permissions"
      placement="top-start"
      width={288}
      trigger={(trigger) => (
        <MenuButton trigger={trigger} icon="shield" aria-label={`Permissions: ${current.label}`}>
          {current.label}
        </MenuButton>
      )}
    >
      <MenuNote>What the agent may do without asking</MenuNote>
      {MODES.map((m) => (
        <MenuItem key={m.mode} checked={m.mode === mode} description={m.hint} onSelect={() => onChange(m.mode)}>
          {m.label}
        </MenuItem>
      ))}
    </Menu>
  );
}
