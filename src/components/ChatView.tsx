import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../chats/client";
import { INSERT_INTO_COMPOSER, type InsertIntoComposer } from "../chats/composerEvents";
import { useFindInChat } from "../chats/findInChat";
import { nextPromptOf, stripHubNote, stripNextPrompt } from "../chats/nextPrompt";
import { ApprovalCards, DecidedGroup, useDecided } from "../approvals/ApprovalCards";
import { AnsweredGroup, QuestionCards, useAnsweredQuestions } from "./QuestionCards";
import { ReadingLayer } from "./ReadingLayer";
import { ReplyWork } from "./ReplyWork";
import { createTranscriptCache } from "../chats/transcriptCache";
import { useChatSubagents } from "./SubagentList";
import { TeamBudgetCard } from "./TeamBudgetCard";
import { chooseTeamBudget } from "../chats/chatTeam";
import {
  chatKey,
  type ChatContextInfo,
  type ChatSpend,
  type ChatSummary,
  type ChatTool,
  type Effort,
  type Engine,
  type HandoffInfo,
  type LocalSourceId,
  type ModelFamily,
  type PermissionMode,
  type TeamBudgetChoice,
  type ChatRef,
  type PlanTask,
  type SwitchCarry,
  type SwitchTarget,
  type Transcript,
} from "../chats/api";
import { isQuotaError, pickBestFallback, quotaForTarget } from "../chats/quotaHelper";
import { TOOL_NAME } from "../chats/ProjectsTree";
import {
  clearItems,
  onNewChat,
  saveMode,
  savedMode,
  sendMessage,
  startNewChat,
  steerMessage,
  stopReply,
  switchChat,
  useLiveChat,
  type PastTasks,
} from "../chats/liveRuns";
import {
  pauseFollowUps,
  queueFollowUp,
  queueFollowUpFirst,
  removeFollowUp,
  useFollowUps,
  type FollowUp,
} from "../chats/followUps";
import { FollowUpList } from "./FollowUpList";
import { FolderPicker, fitEffort, useNewChatPicks } from "./NewChatControls";
import { matchModel } from "../chats/modelMatch";
import { ChatFolderMenu } from "./ChatFolderMenu";
import { BranchPicker } from "./BranchPicker";
import { WorktreeMenu } from "./WorktreeMenu";
import { refreshWorktrees, useWorktrees, worktreeFor } from "../chats/worktrees";
import { FitRow } from "./composer/ToolbarRow";
import { BOTTOM_ROW, TOP_ROW } from "./composer/fitRow";
import { ModelControl } from "./ModelControl";
import { splitAttached } from "./composer/attachedText";
import { buildModelControlProps } from "./modelControlProps";
import { UsageDialButton } from "./UsageDialButton";
import { useApplyKeepAlive } from "../chats/useApplyKeepAlive";
import { ON_THIS_PC, localModelOf, type LocalModel } from "./ThisComputerCard";
import { ChatContextDialog, type ChatContextPanelState } from "./ChatContextCard";
import { api as settingsApi } from "../settings/client";
import type { AppSettings } from "../settings/api";
import { api as strataApi } from "../strata/client";
import { api as systemApi } from "../system/client";
import { openStrataLoad, setOllamaLoaded, unloadOtherLocalModels } from "../system/localLoad";
import {
  cancelQueued,
  queueSend,
  retryQueued,
  takeQueuedText,
  useQueuedSend,
  type QueuedSend,
} from "../chats/queuedSend";
import { api as usageApi } from "../usage/client";
import type { ProviderQuota } from "../usage/api";
import { HomeOverview, type HomeLinks } from "../home/HomeOverview";
import { pausedPlan } from "../home/pausedPlan";
import ChatJobCard from "../jobs/ChatJobCard";
import StartJobDialog, { type RosterPresetOption } from "../jobs/StartJobDialog";
import { api as jobsApi } from "../jobs/client";
import type { Job } from "../jobs/api";
import type { ChatSeed } from "../claudeweb/seed";
import { ChatTasks } from "./ChatTasks";
import { useComposer, type HubAction } from "./composer/useComposer";
import { CommandCards } from "./composer/CommandCards";
import { addCard, updateCard } from "./composer/cards";
import { ChangedFilesDock } from "../artifacts/ChatArtifacts";
import { foldStepLine, WorkingIndicator } from "./ActivityTrail";
import { foldTitle, groupReplies, hasFold, placeInReplies, type Block, type ReplyNote } from "../chats/replyGroups";
import { trimShownByLive } from "../chats/liveTranscript";
import { adoptQuestions, dismissTimedOut, forgetUnscopedQuestions, useApprovals } from "../approvals/store";
import { actionNoun, clock, shortAction } from "../approvals/describe";
import { FolderColumn, useChatFolder } from "../files/folderContext";
import { StreamingReply } from "../files/MarkdownBlocks";
import { ReplyQuestion } from "../files/QuestionFence";
import { cleanEmbeds, fenceBareQuestions } from "../files/directives";
import { isBareQuestion, lastQuestionSource } from "../files/questions";
import { ReplyWithFiles } from "../files/ReplyFiles";
import { formatTokens } from "../lib/format";
import { formatAge, toTimestampMs } from "../lib/time";
import {
  Badge,
  Button,
  Callout,
  Dialog,
  FindBar,
  Icon,
  Menu,
  MenuButton,
  MenuItem,
  MenuNote,
  MenuSeparator,
  ProviderMark,
  ReplyFold,
  type FoldItem,
  Segmented,
  StatusDot,
  useMenuClose,
  useToast,
  type IconName,
} from "../ui";

/** `short` is the one-word form the chat box uses when it is tight, before it shows only the icon. */
const MODES: { mode: PermissionMode; label: string; short: string; hint: string }[] = [
  { mode: "ask", label: "Ask every time", short: "Ask", hint: "Asks you before each edit and risky command" },
  { mode: "acceptEdits", label: "Accept edits", short: "Edits", hint: "File edits yes, risky commands ask you" },
  { mode: "plan", label: "Plan only", short: "Plan", hint: "Reads and plans, changes nothing" },
  { mode: "fullAccess", label: "Full access", short: "Full", hint: "Edits and runs any command without asking" },
];

/** The model leading a chat: its provider or local source, and its name. */
export interface ChatLead {
  provider: string;
  label: string;
}

/** Kept outside the view, so leaving Chat for another tab does not lose it (T-170). */
const transcripts = createTranscriptCache<Awaited<ReturnType<typeof api.loadTranscript>>>();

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
  blank = false,
  onCleared,
  jobs = [],
  rosters,
  projectFolders = [],
  onOpenJob,
  onJobStarted,
  onPickedLocal,
  onChatContextChange,
  onTasksChange,
  onLeadChange,
  newTeam = null,
  settingsVersion = 0,
  onChangeApprovalTimeout,
  seed = null,
  onSeedUsed,
  home,
}: {
  chat: ChatSummary | null;
  defaultFolder: string | null;
  /** Opens a chat; null shows the new-chat screen. */
  onOpenChat: (chat: ChatSummary | null) => void;
  /** Shows an empty chat (after /clear) instead of the home overview while no chat is open. */
  blank?: boolean;
  /** Called when /clear emptied the chat, just before the chat is closed. */
  onCleared?: () => void;
  jobs?: Job[];
  rosters?: RosterPresetOption[];
  projectFolders?: string[];
  onOpenJob?: (jobId: string, startedJob?: Job) => void;
  onJobStarted?: (startedJob: Job) => void;
  /** The new-chat picker's or pending switch's Local · API model, for the context panel's
   * "This computer" card (T-039, T-046); null when another kind of model is active. */
  onPickedLocal?: (local: { source: LocalSourceId; model: string } | null) => void;
  /** Live context window breakdown & actions for the active chat, shown in the side panel's Overview (T-046). */
  onChatContextChange?: (state: ChatContextPanelState | null) => void;
  /** The task list the chat shows, for the context panel's Plan (T-072). */
  onTasksChange?: (tasks: PlanTask[] | null) => void;
  /** The model the owner talks to, which leads the team in a chat (T-144). */
  onLeadChange?: (lead: ChatLead | null) => void;
  /** The team picked for the next new chat (T-144); null follows the default one. */
  newTeam?: string | null;
  /** Incremented by App when Settings closes so ChatView reloads switching/quota settings. */
  settingsVersion?: number;
  /** Opens Settings on the approval timeout (the timed-out line's "Change timeout", T-065). */
  onChangeApprovalTimeout?: () => void;
  /** A prepared first message from Explore or Claude artifacts (T-088); used on the new-chat screen. */
  seed?: ChatSeed | null;
  /** Called once the seed is in the composer, so App can drop it. */
  onSeedUsed?: () => void;
  /** What waits, runs or ended, for Home above a new chat's message box (T-165). */
  home: HomeLinks;
}) {
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<PermissionMode>("acceptEdits");
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const pendingKeyRef = useRef<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const toast = useToast();
  const [jobDialogOpen, setJobDialogOpen] = useState(false);
  // T-024: copying an Antigravity app chat for the CLI, after the owner confirms.
  const [copyOpen, setCopyOpen] = useState(false);
  const [copying, setCopying] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  const [cancellingJobIds, setCancellingJobIds] = useState<Set<string>>(() => new Set());
  const [jobActionError, setJobActionError] = useState<string | null>(null);
  // T-046: model switching, handoff preview, and quota callouts in open chats.
  const [appSettings, setAppSettings] = useState<AppSettings | null>(null);
  const [quotas, setQuotas] = useState<ProviderQuota[]>([]);
  const [pendingSwitch, setPendingSwitch] = useState<SwitchTarget | null>(null);
  const [switchCarry, setSwitchCarry] = useState<SwitchCarry>("handoff");
  const [handoffInfo, setHandoffInfo] = useState<HandoffInfo | null>(null);
  // The changed-files bar is up over the bottom of the chat, so the transcript leaves room under it (T-097).
  // T-097: pixels the changed-files bar covers above the message box (0 when hidden).
  const [trayRoom, setTrayRoom] = useState(0);
  const prevTrayRoom = useRef(0);
  const [viewHandoff, setViewHandoff] = useState<{ text: string; tokens?: number } | null>(null);
  const [dismissedWarnKey, setDismissedWarnKey] = useState<string | null>(null);
  const [contextInfo, setContextInfo] = useState<ChatContextInfo | null>(null);
  const [spend, setSpend] = useState<ChatSpend | null>(null);
  const [contextDialogOpen, setContextDialogOpen] = useState(false);
  const [clearOpen, setClearOpen] = useState(false);
  const [clearBusy, setClearBusy] = useState(false);
  const [clearError, setClearError] = useState<string | null>(null);
  const [contextRefreshing, setContextRefreshing] = useState(false);
  const [contextRefreshTick, setContextRefreshTick] = useState(0);
  const [contextBusy, setContextBusy] = useState<"reset" | "compact" | null>(null);
  const modelButtonRef = useRef<HTMLButtonElement | null>(null);
  const aliveRef = useRef(true);
  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);
  const activeChatKeyRef = useRef<string | null>(null);
  const currentChatKey = chat ? chatKey(chat) : null;
  activeChatKeyRef.current = currentChatKey;
  const newChat = useNewChatPicks(defaultFolder);
  const setNewPicks = newChat.setPicks;
  const live = useLiveChat(chat ?? pendingKey);
  const running = live.run !== null;
  // T-101: the chat's worktree (if it runs in one), the new chat's Worktree choice, and the
  // next-message suggestion shown in the empty box after a clean reply.
  const worktrees = useWorktrees();
  const chatWt = chat ? worktreeFor(worktrees, chat.folder) : null;
  const [wtChoice, setWtChoice] = useState<{ on: boolean; base: string | null }>({ on: false, base: null });
  const [wtBusy, setWtBusy] = useState(false);
  const wtBusyRef = useRef(false);
  const newFolderRef = useRef(newChat.picks.folder);
  newFolderRef.current = newChat.picks.folder;
  // A worktree made for this new chat whose first send didn't go through yet (T-101).
  const wtReadyRef = useRef<{ repo: string; base: string; path: string } | null>(null);
  useEffect(() => {
    wtReadyRef.current = null;
    setWtChoice({ on: false, base: null });
  }, [newChat.picks.folder]);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [suggestion, setSuggestion] = useState<{ key: string; text: string } | null>(null);
  const suggestedDoneRef = useRef<Record<string, number>>({});
  useEffect(() => {
    if (running || draft) setSuggestion(null);
  }, [running, draft]);
  // Off in Settings means no instruction is sent at all (`chats/next_prompt.rs`); a tag a model still
  // writes by habit is ignored too.
  const ghost =
    appSettings?.promptSuggestions !== false &&
    suggestion &&
    suggestion.key === (chat ? `${chat.tool}:${chat.id}` : "") &&
    !draft &&
    !running &&
    !chatWt?.removed
      ? suggestion.text
      : null;
  // T-110: Claude Code, Antigravity (`agy acp`) and Codex (`codex app-server`) take a message
  // into a running reply; every other tool queues. In a switched chat the reply runs on the
  // active segment's tool.
  const steerTool = transcript?.tool ?? chat?.tool;
  const canSteer = steerTool === "claudeCode" || steerTool === "antigravity" || steerTool === "codex";
  // T-127: background tasks a finished Claude Code reply left running. The next message goes into
  // that same process (a steer), so they keep going; only a send that needs a new process (files,
  // a model change) would end them, and that asks first.
  const workers =
    !running && steerTool === "claudeCode" && live.backgroundRunId ? (live.backgroundTasks?.length ?? 0) : 0;
  // What the "End running workers?" dialog would go on to do: the send, a reset, or a compact.
  type EndWorkersAsk = { kind: "send" } | { kind: "reset" | "compact"; fromSlash?: boolean };
  const [endWorkersAsk, setEndWorkersAsk] = useState<EndWorkersAsk | null>(null);
  // The dialog keeps its last wording while it closes, so a confirmed reset never flashes "send".
  const lastAsk = useRef<EndWorkersAsk["kind"]>("send");
  if (endWorkersAsk) lastAsk.current = endWorkersAsk.kind;
  const askMode = endWorkersAsk?.kind ?? lastAsk.current;
  // The workers' process runs in the mode it started with; a message in another mode can't join it.
  const modeChanged = workers > 0 && !!live.runMode && live.runMode !== mode;
  // Workers that end while the dialog is open leave nothing to ask about: close it (draft kept).
  useEffect(() => {
    if (workers === 0) setEndWorkersAsk(null);
  }, [workers]);
  const followUps = useFollowUps(currentChatKey);
  // A chat the hub just started isn't in the index until its first reply finishes.
  const waitingForNew = !!chat?.isNew && live.doneCount === 0;
  const end = useRef<HTMLDivElement>(null);
  // T-089: Ctrl+F finds in the messages; the Quote button puts text in the message box.
  const feedRef = useRef<HTMLDivElement>(null);
  const find = useFindInChat(feedRef, currentChatKey);
  const askedCount = useApprovals().pending.filter(
    (r) => r.source.kind === "chat" && r.source.chatId === (chat?.id ?? null),
  ).length;
  const asked = askedCount > 0;
  useEffect(() => {
    const onInsert = (e: Event) => {
      const { text } = (e as CustomEvent<InsertIntoComposer>).detail;
      setDraft((d) => (d.trim() ? `${d.replace(/\s+$/, "")}\n\n${text}` : text));
    };
    window.addEventListener(INSERT_INTO_COMPOSER, onInsert);
    return () => window.removeEventListener(INSERT_INTO_COMPOSER, onInsert);
  }, []);
  const jobFolder = chat ? chat.folder : newChat.picks.folder;
  const chatJobs = chat
    ? jobs.filter((j) => j.chatId === chat.id).sort((a, b) => toTimestampMs(a.createdAt) - toTimestampMs(b.createdAt))
    : [];

  const chatViaLocal = localModelOf(chat?.via);
  const activeSource: LocalSourceId | null = chat
    ? (transcript?.source ?? chatViaLocal?.source ?? chat.pendingSource ?? null)
    : null;
  const activeModel = chat ? (transcript?.model ?? chatViaLocal?.model ?? chat.pendingModel ?? "") : "";
  const activeModelLabel = chat
    ? (transcript?.modelLabel ?? chat.via ?? chat.pendingModel ?? TOOL_NAME[chat.tool])
    : "";

  // T-039 / T-046: report the active/pending Local · API model to App for "This computer".
  const pickedSource = !chat ? newChat.picks.source : null;
  const pickedModel = pickedSource && newChat.family ? newChat.picks.model : null;
  const effectiveLocalSource = !chat ? pickedSource : pendingSwitch ? pendingSwitch.source : activeSource;
  const effectiveLocalModel = !chat ? pickedModel : pendingSwitch ? pendingSwitch.model : activeModel;
  useEffect(() => {
    onPickedLocal?.(
      effectiveLocalSource && effectiveLocalModel ? { source: effectiveLocalSource, model: effectiveLocalModel } : null,
    );
  }, [onPickedLocal, effectiveLocalSource, effectiveLocalModel]);

  // The team's lead in a chat is whichever model it runs on, or the one picked for a new chat.
  const leadProvider: string = chat
    ? (activeSource ?? transcript?.tool ?? chat.tool)
    : (newChat.picks.source ?? newChat.picks.tool);
  const leadLabel = chat ? activeModelLabel : (newChat.family?.label ?? newChat.picks.model);
  useEffect(() => {
    onLeadChange?.(leadLabel ? { provider: leadProvider, label: leadLabel } : null);
  }, [onLeadChange, leadProvider, leadLabel]);

  useEffect(() => {
    let alive = true;
    settingsApi
      .getSettings()
      .then((s) => alive && setAppSettings(s))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [settingsVersion]);

  useEffect(() => {
    if (appSettings && !pendingSwitch) {
      setSwitchCarry(appSettings.switchCarry);
    }
  }, [appSettings, pendingSwitch]);

  useEffect(() => {
    if (running) return;
    let alive = true;
    usageApi
      .getProviderQuotas()
      .then((q) => alive && setQuotas(q))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [currentChatKey, live.doneCount, running]);

  // The launch-time Claude Code reading lands a few seconds after the window opens.
  useEffect(
    () =>
      usageApi.onClaudeQuotaUpdated(() => {
        usageApi
          .getProviderQuotas()
          .then((q) => aliveRef.current && setQuotas(q))
          .catch(() => {});
      }),
    [],
  );

  useEffect(() => {
    if (!chat || waitingForNew) {
      setContextInfo(null);
      setContextRefreshing(false);
      return;
    }
    let alive = true;
    api
      .getChatContext(chat.tool, chat.id)
      .then((info) => alive && setContextInfo(info))
      .catch(() => alive && setContextInfo(null))
      .finally(() => alive && setContextRefreshing(false));
    return () => {
      alive = false;
    };
  }, [chat, waitingForNew, live.doneCount, live.contextTick, running, contextRefreshTick]);

  // A subagent that ends mid-reply changes the total too.
  const endedSubagents = (live.subagents ?? []).filter((s) => s.status !== "spawning" && s.status !== "running").length;
  useEffect(() => {
    if (!chat || waitingForNew) {
      setSpend(null);
      return;
    }
    let alive = true;
    api
      .getChatSpend(chat.tool, chat.id)
      .then((s) => alive && setSpend(s))
      .catch(() => alive && setSpend(null));
    return () => {
      alive = false;
    };
  }, [chat, waitingForNew, live.doneCount, running, endedSubagents, contextRefreshTick]);

  useEffect(() => {
    if (!chat || waitingForNew) {
      setHandoffInfo(null);
      return;
    }
    let alive = true;
    api
      .getChatHandoff(chat.tool, chat.id, pendingSwitch)
      .then((info) => alive && setHandoffInfo(info))
      .catch(() => alive && setHandoffInfo(null));
    return () => {
      alive = false;
    };
  }, [chat, waitingForNew, live.doneCount, pendingSwitch]);

  // Loads the history on open, and again after a Claude Code reply finishes (the session
  // file then holds it). A loaded Claude Code history replaces the live copy unless a reply
  // is still running. Antigravity history is decoded too (T-024), so the same goes for it
  // whenever its file could be read.
  // `live` is this chat's state, so doneCount changes only when this chat's reply ends.
  const chatTool = chat?.tool ?? null;
  const chatId = chat?.id ?? null;
  const hasThread = Boolean(chat?.thread);
  // A brand-new unthreaded chat has no history until its first reply ends; a switched chat
  // already has prior segments in its thread and must keep showing them while running.
  const waitingForNewTranscript = waitingForNew && !hasThread;
  const runningRef = useRef(running);
  runningRef.current = running;
  // Chat key whose transcript is currently loaded (or carried across a same-thread model switch).
  const transcriptLoadedKeyRef = useRef<string | null>(null);
  // Set by adoptSwitchedChat right before onOpenChat so the reset effect keeps prior history visible.
  const adoptedKeyRef = useRef<string | null>(null);
  const liveItemsRef = useRef(live.items);
  liveItemsRef.current = live.items;

  useEffect(() => {
    const adoptedSameThread = currentChatKey !== null && adoptedKeyRef.current === currentChatKey;
    adoptedKeyRef.current = null;
    if (adoptedSameThread && chat) {
      // Keep the prior messages visible while the switched session runs; refresh session metadata
      // so the composer pill and tool checks reflect the newly adopted model/tool.
      if (transcriptLoadedKeyRef.current !== null) {
        transcriptLoadedKeyRef.current = currentChatKey;
      }
      setTranscript((prev) =>
        prev
          ? {
              ...prev,
              tool: chat.tool,
              id: chat.id,
              title: chat.title,
              folder: chat.folder,
              canContinue: true,
              model: chat.pendingModel ?? null,
              modelLabel: chat.via ?? chat.pendingModel ?? TOOL_NAME[chat.tool],
              source: chat.pendingSource ?? null,
              engine: chat.pendingSource ? (chat.tool === "hub" ? "plain" : "claudeCode") : null,
              effort: null,
              thread: chat.thread ?? prev.thread,
              tasks: [],
            }
          : null,
      );
    } else {
      transcriptLoadedKeyRef.current = null;
      setTranscript(null);
      setDraft("");
      setSuggestion(null);
      setContextBusy(null);
    }
    setError(null);
    setNote(null);
    setJobDialogOpen(false);
    setJobActionError(null);
    setCopyOpen(false);
    setCopyError(null);
    setPendingSwitch(null);
    setHandoffInfo(null);
    setViewHandoff(null);
    setDismissedWarnKey(null);
    setContextInfo(null);
    setSpend(null);
    setContextDialogOpen(false);
    setClearOpen(false);
    setClearError(null);
    setEndWorkersAsk(null);
    setContextRefreshing(false);
    setSwitchCarry(appSettings?.switchCarry ?? "handoff");
    pendingKeyRef.current = null;
    setPendingKey(null);
    if (chat) setMode(savedMode(chat));
    // Only reset per-chat UI state when switching to a different chat key.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentChatKey]);

  // T-088: put a prepared first message from Explore or Claude artifacts in the new-chat composer,
  // once per hand-off. Declared after the effect above, which clears the draft on a chat change.
  // Applied again if React runs the effects twice on mount (dev); App clears the seed once used.
  useEffect(() => {
    if (!seed || chat) return;
    // Words already typed in the new-chat box stay; the prepared message goes under them.
    setDraft((d) => (d.trim() ? `${d.replace(/\s+$/, "")}\n\n${seed.text}` : seed.text));
    if (seed.mode) setMode(seed.mode);
    const { folder } = seed;
    if (folder) setNewPicks((p) => ({ ...p, folder }));
    onSeedUsed?.();
  }, [seed, chat, onSeedUsed, setNewPicks]);

  useEffect(() => {
    if (!chatTool || !chatId) {
      transcriptLoadedKeyRef.current = null;
      setTranscript(null);
      return;
    }
    const key = `${chatTool}:${chatId}`;
    // Skip only while a brand-new unthreaded chat has no history yet, or while this chat is
    // running and we already have its pre-run transcript on screen. Re-runs when `running` flips
    // to false so a finished, failed, or cancelled run loads the full stitched history.
    if (waitingForNewTranscript) return;
    if (runningRef.current && transcriptLoadedKeyRef.current === key) return;
    let alive = true;
    // A chat opened before shows at once; the read below brings it up to date (T-170).
    const cached = transcriptLoadedKeyRef.current === key ? undefined : transcripts.get(key);
    if (cached) setTranscript(trimShownByLive(cached, liveItemsRef.current));
    api
      .loadTranscript(chatTool, chatId)
      .then((t) => {
        if (!alive) return;
        transcripts.set(key, t);
        const stillRunning = runningRef.current;
        transcriptLoadedKeyRef.current = key;
        setError(null);
        // agy writes the reply to its file as it ends; clear only once the file shows it.
        // A failed or stopped run keeps its live item: the error and quota callout stay visible.
        // Only once the history holds the reply: a brand-new chat's file may not have it yet, and
        // clearing then would leave the chat blank until it is reopened.
        const lastKind = liveItemsRef.current[liveItemsRef.current.length - 1]?.kind;
        const keepLive = stillRunning || lastKind === "failed" || lastKind === "stopped";
        const lastMsg = t.messages[t.messages.length - 1];
        const clear = !keepLive && lastMsg?.role === "assistant";
        // T-101: after a reply this view saw finish cleanly, its own <next-prompt> line is the suggestion,
        // unless the reply ends with an unanswered question card (T-121) that already asks for input.
        if (!keepLive && lastMsg?.role === "assistant" && live.doneCount > (suggestedDoneRef.current[key] ?? 0)) {
          suggestedDoneRef.current[key] = live.doneCount;
          let lastUser = -1;
          for (let i = t.messages.length - 1; i >= 0; i--) {
            if (t.messages[i].role === "user") {
              lastUser = i;
              break;
            }
          }
          const lastTurnText = t.messages
            .slice(lastUser + 1)
            .filter((m) => m.role === "assistant")
            .map((m) => m.text)
            .join("\n\n");
          const hasQuestion = lastQuestionSource(replyText(stripNextPrompt(lastTurnText))) !== null;
          const next = hasQuestion ? null : nextPromptOf(lastMsg.text);
          if (!draftRef.current && next) setSuggestion({ key, text: next });
        }
        // Whenever the live items stay, the history leaves out the turns they show, or the prompt
        // and its reply appear twice (T-128).
        setTranscript(clear ? t : trimShownByLive(t, liveItemsRef.current));
        if (clear) clearItems({ tool: chatTool, id: chatId });
      })
      .catch((e) => alive && setError(typeof e === "string" ? e : "Couldn't load this chat."));
    return () => {
      alive = false;
    };
  }, [chatTool, chatId, live.doneCount, waitingForNewTranscript, running]);

  useEffect(
    () =>
      onNewChat((oldKey, created) => {
        if (pendingKeyRef.current === oldKey) {
          // The question lines a new chat was asked now belong to its real id.
          adoptQuestions(created.id);
          onOpenChat(created);
        }
      }),
    [onOpenChat],
  );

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
  // Pictures, cards and late history grow the chat after it was scrolled to the end, which left the
  // view partway up (T-170). Stay at the end while following, except right after the owner opens or
  // closes a fold, which must not move under the pointer.
  const toggledAt = useRef(0);
  const noteToggle = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    if (feedRef.current?.contains(target) && target.closest("[aria-expanded], summary"))
      toggledAt.current = performance.now();
  };
  useEffect(() => {
    const column = feedRef.current;
    if (!column) return;
    const observer = new ResizeObserver(() => {
      if (!follow.current) return;
      if (performance.now() - toggledAt.current > 500) return void end.current?.scrollIntoView({ block: "end" });
      // A fold the owner opened may have pushed the end away: then stop following it.
      const box = column.parentElement;
      if (box) follow.current = box.scrollHeight - box.scrollTop - box.clientHeight < 120;
    });
    observer.observe(column);
    return () => observer.disconnect();
  }, [currentChatKey, feedRef]);
  useEffect(() => {
    if (live.items[live.items.length - 1]?.kind === "user") follow.current = true;
    if (follow.current) end.current?.scrollIntoView({ block: "end" });
  }, [transcript, live.items, chatJobs.length]);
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
  /** True when `local` can take a message now; "queue" for a Strata model that isn't serving yet
   * (T-047): the message waits in the chat while it loads, and the Load form opens unless a load
   * of that model is already under way. */
  const readyToSend = async (local: LocalModel | null, isStale: () => boolean): Promise<boolean | "queue"> => {
    if (local?.source === "strata") {
      // If the runs can't be read, send anyway: start_chat refuses a model Strata isn't serving.
      const runs = await strataApi.strataRuns().catch(() => null);
      if (isStale()) return false;
      if (!runs || runs.some((r) => r.id === local.model && r.state === "ready")) return true;
      const loading = runs.some((r) => r.id === local.model && (r.state === "preparing" || r.state === "starting"));
      if (!loading) openStrataLoad(local.model);
      return "queue";
    }
    if (local?.source === "ollama") {
      const loaded = await systemApi.ollamaLoaded(local.model).catch(() => null);
      if (isStale()) return false;
      if (loaded === false) {
        const model = local.model;
        void setOllamaLoaded(model, true).catch((e: unknown) => {
          if (!isStale()) setNote(`Ollama couldn't load ${model}: ${e instanceof Error ? e.message : String(e)}`);
        });
      }
    }
    return !isStale();
  };

  // Keyed per chat (null for new chat, undefined when idle) so a stalled unload can't leak across chats.
  const sendingKeyRef = useRef<string | null | undefined>(undefined);
  const sendSeqRef = useRef(0);
  // One message waiting for its Strata model to load (T-047). `key` is the chat it belongs to
  // (null for a new chat); `go` is the send it runs once the model is ready.
  const queued = useQueuedSend();
  const queuedHere = queued !== null && queued.key === currentChatKey;
  // A new-chat screen with nothing started forgets the question lines of an earlier new chat.
  useEffect(() => {
    if (!chat && !pendingKey && !queuedHere) forgetUnscopedQuestions();
  }, [chat, pendingKey, queuedHere]);
  // Only a message still waiting blocks another send; a "Not sent" one doesn't.
  const waitingHere = queuedHere && !queued.failed;
  /** Sends `text` once the model is ready; optionally clears the draft only if unchanged. */
  const sendTextChecked = async (
    text: string,
    local: LocalModel | null,
    clearDraft: boolean,
    go: (t: string) => void,
    unloadOthers = false,
  ): Promise<boolean> => {
    const expectedChatKey = activeChatKeyRef.current;
    if (sendingKeyRef.current === expectedChatKey) return false;
    sendingKeyRef.current = expectedChatKey;
    const seq = ++sendSeqRef.current;
    const isStale = () =>
      !aliveRef.current || activeChatKeyRef.current !== expectedChatKey || sendSeqRef.current !== seq;
    try {
      if (unloadOthers && local) {
        const timer = window.setTimeout(() => {
          if (!isStale()) setNote("Unloading previous local model…");
        }, 150);
        // A Strata model that hasn't stopped yet fails the unload: don't load a second model beside it.
        let unloadError: string | null = null;
        try {
          await unloadOtherLocalModels(local).catch((e: unknown) => {
            unloadError = e instanceof Error ? e.message : String(e);
          });
        } finally {
          clearTimeout(timer);
        }
        if (isStale()) return false;
        if (unloadError) {
          setNote(unloadError);
          return false;
        }
      }
      const ready = await readyToSend(local, isStale);
      if (isStale()) return false;
      if (ready === "queue" && local) {
        setNote(null);
        queueSend({ key: expectedChatKey, text, model: local.model, go });
        if (clearDraft) setDraft((d) => (d === text ? "" : d));
        return true;
      }
      if (!ready) return false;
      setNote(null);
      go(text);
      if (clearDraft) setDraft((d) => (d === text ? "" : d));
      return true;
    } finally {
      if (sendingKeyRef.current === expectedChatKey && sendSeqRef.current === seq) {
        sendingKeyRef.current = undefined;
      }
    }
  };
  const queuedActions = {
    onOpenLoad: () => queued && openStrataLoad(queued.model),
    onCancel: cancelQueued,
    onRetry: retryQueued,
    onEdit: () => {
      const text = takeQueuedText();
      if (text) setDraft((d) => (d ? `${text}\n\n${d}` : text));
    },
  };

  const sendChecked = (local: LocalModel | null, go: (text: string) => void, unloadOthers = false) =>
    sendTextChecked(draft, local, true, go, unloadOthers);

  const cloudUnloadAfterSwitch = (nextLocal: LocalModel | null) =>
    !nextLocal && activeSource && ON_THIS_PC.includes(activeSource)
      ? () => void unloadOtherLocalModels(null).catch(() => {})
      : undefined;

  const adoptSwitchedChat = (adopted: ChatSummary) => {
    if (activeChatKeyRef.current === currentChatKey || activeChatKeyRef.current === chatKey(adopted)) {
      adoptedKeyRef.current = chatKey(adopted);
      onOpenChat(adopted);
    }
  };

  /** Puts the user's chosen model (and typed text) back when a switch request failed, if still on this chat. */
  const restoreSwitch = (target: SwitchTarget | null, text: string | null) => () => {
    if (!aliveRef.current || activeChatKeyRef.current !== currentChatKey) return;
    // A failed reset restores only the draft: re-picking the active model would turn the next send into a switch.
    if (target) setPendingSwitch(target);
    if (text) setDraft((d) => d || text);
    // The files that went with the message come back too, so a failed switch loses nothing.
    composer.restoreAttachments();
  };

  /** A message sent while a reply runs (T-110): "steer" puts it into the reply (Claude Code chats),
   * "queue", or a tool that can't steer, holds it until the reply ends. Called by `send`. */
  const sendWhileRunning = async (how: "steer" | "queue") => {
    if (!chat || !currentChatKey) return;
    if (composer.hasAttachments || pendingSwitch) {
      setNote("Files and a model change can't join a running reply. Send them once it has finished.");
      return;
    }
    const text = draft.trim();
    setDraft("");
    setNote(null);
    if (how === "steer" && canSteer) await steerOrQueue(text);
    else queueFollowUp(currentChatKey, text);
  };

  /** Steers `text` into the running reply; when the backend refuses, queues it (at the front when it
   * came from the queue) and says so. Called by `sendWhileRunning` and "Steer now". */
  const steerOrQueue = async (text: string, fromQueue = false) => {
    if (!chat || !currentChatKey) return;
    const key = currentChatKey;
    const err = await steerMessage(chat, text);
    if (err === null) return;
    if (fromQueue) queueFollowUpFirst(key, text);
    else queueFollowUp(key, text);
    if (activeChatKeyRef.current === key) {
      setNote(
        err === api.NOT_STEERABLE
          ? "This reply can't take a message now. It is queued and sent when the reply ends."
          : `${err.replace(/\.$/, "")}. The message is queued instead.`,
      );
    }
  };

  const activePcLocal =
    activeSource && ON_THIS_PC.includes(activeSource) && activeModel
      ? { source: activeSource, model: activeModel }
      : null;

  // T-110: once the reply has ended, the first queued message goes out through the normal send
  // path (it is removed from the queue only when it really starts). A Stop or failure holds the
  // list (followUps.paused); so does a pending model switch or a message waiting for its model.
  const drainNext = () => {
    const next = followUps.items[0];
    if (!chat || !currentChatKey || !next || drainingRef.current === next.id || chatWt?.removed) return;
    drainingRef.current = next.id;
    const key = currentChatKey;
    // Background tasks still run: the queued message goes in alongside them (T-127).
    if (workers > 0) {
      removeFollowUp(key, next.id);
      void steerIntoWorkers(next.text);
      return;
    }
    const sendMode = mode;
    void sendTextChecked(
      next.text,
      activePcLocal,
      false,
      (t) => {
        // The model may have taken a while to load: this chat may not be the open one any more.
        if (activeChatKeyRef.current !== key) {
          drainingRef.current = null;
          return;
        }
        removeFollowUp(key, next.id);
        void sendMessage(chat, t, sendMode);
      },
      activePcLocal !== null,
    );
  };
  const drainNextRef = useRef(drainNext);
  drainNextRef.current = drainNext;
  const drainingRef = useRef<number | null>(null);
  // An unread steer is answered by the CLI as its own next turn: sending now would end that process.
  const steerUnread = live.items.some((i) => i.kind === "user" && i.steer);
  const drainId =
    chat && !running && !pendingSwitch && !waitingHere && !followUps.paused && !steerUnread && !chatWt?.removed
      ? (followUps.items[0]?.id ?? null)
      : null;
  useEffect(() => {
    if (running) drainingRef.current = null;
    if (drainId !== null) drainNextRef.current();
  }, [drainId, running]);

  const editFollowUp = (item: FollowUp) => {
    if (!currentChatKey) return;
    removeFollowUp(currentChatKey, item.id);
    setDraft((d) =>
      d
        ? `${item.text}

${d}`
        : item.text,
    );
  };
  /** Sends `text` into the process still running this chat's background tasks (T-127). If the
   * last task ended as it went out, the process has closed its input: the message goes out as a
   * normal new reply then (nothing is left to end). Called by `send` and `drainNext`. */
  /** Resolves to whether the message went out or is held in the queue. */
  const steerIntoWorkers = async (text: string): Promise<boolean> => {
    if (!chat || !currentChatKey || chatWt?.removed) return false;
    const key = currentChatKey;
    const err = await steerMessage(chat, text);
    if (err === null) return true;
    if (err !== api.NOT_STEERABLE) {
      // Held, not retried: the queue would send it again at once and be refused again.
      queueFollowUpFirst(key, text);
      pauseFollowUps(key, "failed");
      if (activeChatKeyRef.current === key) setNote(`${err.replace(/\.$/, "")}. The message is held in the queue.`);
      return true;
    }
    if (activeChatKeyRef.current !== key) {
      queueFollowUpFirst(key, text);
      return true;
    }
    setNote("The workers had just finished, so this went out as a new reply.");
    const sendMode = mode;
    return sendTextChecked(
      text,
      activePcLocal,
      false,
      (t) => void sendMessage(chat, t, sendMode),
      activePcLocal !== null,
    );
  };

  const steerFollowUpNow = (item: FollowUp) => {
    if (!currentChatKey || chatWt?.removed) return;
    removeFollowUp(currentChatKey, item.id);
    void steerOrQueue(item.text, true);
  };

  /** `endWorkers`: the owner confirmed that this send may end the chat's background tasks (T-127). */
  const send = async (how: "steer" | "queue" = "steer", endWorkers = false) => {
    if (!chat || !draft.trim()) return;
    setSuggestion(null);
    if (chatWt?.removed) return setNote("This chat's worktree was removed, so it can't continue. Start a new chat.");
    if (composer.interceptSend()) return;
    if (running) return sendWhileRunning(how);
    if (waitingHere) return setNote("A message is already waiting for the model to load.");
    if (workers > 0 && !endWorkers) {
      // Files, a model change and another permission mode need a new process, which ends the
      // tasks: ask first.
      if (composer.hasAttachments || pendingSwitch || modeChanged) return setEndWorkersAsk({ kind: "send" });
      const text = draft.trim();
      setDraft("");
      setNote(null);
      if (!(await steerIntoWorkers(text))) keepInBox(text);
      return;
    }
    if (pendingSwitch) {
      const target = pendingSwitch;
      const carry = switchCarry;
      const local =
        target.source && ON_THIS_PC.includes(target.source) ? { source: target.source, model: target.model } : null;
      const afterSwitch = cloudUnloadAfterSwitch(local);
      await sendChecked(
        local,
        (text) => {
          setPendingSwitch(null);
          void switchChat(
            chat,
            target,
            carry,
            composer.outgoing(text),
            mode,
            adoptSwitchedChat,
            afterSwitch,
            false,
            restoreSwitch(target, text),
          );
        },
        local !== null,
      );
      return;
    }
    await sendChecked(
      activePcLocal,
      (text) => void sendMessage(chat, composer.outgoing(text), mode),
      activePcLocal !== null,
    );
  };

  // Why a message can't be sent to this chat right now, for the timed-out "Retry" (T-065).
  const retryBlocked: string | null = running
    ? "The agent is still replying. Retry once it has finished."
    : chatWt?.removed
      ? "This chat's worktree was removed, so it can't continue. Start a new chat."
      : pendingSwitch
        ? "Finish or cancel the model switch first."
        : waitingHere
          ? "A message is already waiting for the model to load."
          : transcript && !transcript.canContinue
            ? "This chat can't take new messages here."
            : modeChanged
              ? "Background workers are running in another permission mode. Switch back or stop them first."
              : null;

  /** Sends the agent a short message through the composer's own send path, so the denied step
   * is asked for again (raising a fresh approval request). Steers into live background workers
   * (T-127) instead of starting a new process that would end them. */
  const retryDenied = (text: string) => {
    if (!chat || retryBlocked !== null) return;
    if (workers > 0) {
      void steerIntoWorkers(text);
      return;
    }
    void sendTextChecked(text, activePcLocal, false, (t) => void sendMessage(chat, t, mode), activePcLocal !== null);
  };

  /** A question card's answer (T-121) goes out as the owner's next message: steered into the
   * reply while it runs (queued when the tool can't take a steer), sent normally after it ends. */
  const answerQuestion = async (text: string) => {
    if (!chat || !currentChatKey) throw "This chat isn't open any more.";
    if (chatWt?.removed) throw "This chat's worktree was removed, so it can't continue. Start a new chat.";
    if (running) {
      if (canSteer) await steerOrQueue(text);
      else queueFollowUp(currentChatKey, text);
      return;
    }
    if (retryBlocked !== null) throw retryBlocked;
    // Background tasks are still running (T-127): steer into them instead of killing them.
    if (workers > 0) {
      const err = await steerMessage(chat, text);
      if (err === null) return;
      if (err !== api.NOT_STEERABLE) throw err;
      if (activeChatKeyRef.current !== currentChatKey) {
        queueFollowUpFirst(currentChatKey, text);
        return;
      }
      setNote("The workers had just finished, so this went out as a new reply.");
    }
    await sendTextChecked(text, activePcLocal, false, (t) => void sendMessage(chat, t, mode), activePcLocal !== null);
  };
  const canAnswer = !(transcript && !transcript.canContinue) && !chatWt?.removed;
  // One function for the whole life of the view, so the newest reply's question context stays put.
  const answerRef = useRef(answerQuestion);
  answerRef.current = answerQuestion;
  const stableAnswer = useCallback((text: string) => answerRef.current(text), []);

  const start = async () => {
    if (!draft.trim() || wtBusyRef.current) return;
    setSuggestion(null);
    if (composer.interceptSend()) return;
    if (running) return;
    if (waitingHere) return setNote("A message is already waiting for the model to load.");
    const { picks, family, effort } = newChat;
    if (!family) return setNote("Pick a model first.");
    const { source, engine } = newChat;
    const local = source && engine ? { source: source.id, engine } : null;
    const pcLocal = source && ON_THIS_PC.includes(source.id) ? { source: source.id, model: picks.model } : null;
    // T-101: with Worktree on, the chat starts in a new worktree on its own branch.
    let folder = picks.folder;
    if (wtChoice.on && picks.folder && engine !== "plain") {
      wtBusyRef.current = true;
      setWtBusy(true);
      try {
        const base = wtChoice.base ?? (await api.listBranches(picks.folder)).current;
        if (newFolderRef.current !== picks.folder) return;
        if (!base) throw "This folder isn't on a branch. Open the branch button and pick the branch to start from.";
        const ready = wtReadyRef.current;
        if (ready?.repo === picks.folder && ready.base === base) {
          // Made on an earlier Enter whose send didn't go through: reuse only when repo and base match.
          folder = ready.path;
        } else {
          setNote("Setting up the worktree…");
          const r = await api.createChatWorktree(picks.folder, base, draft);
          void refreshWorktrees();
          if (newFolderRef.current !== picks.folder) return;
          folder = r.worktree.path;
          wtReadyRef.current = { repo: picks.folder, base, path: r.worktree.path };
          const copied = r.copied.length
            ? `, copied ${r.copied.length === 1 ? r.copied[0] : `${r.copied.length} files`}`
            : "";
          const skipped = r.skipped ? ` (${r.skipped} listed files skipped: over the copy limit)` : "";
          const warn = r.copyWarning ? ` (warning: ${r.copyWarning})` : "";
          setNote(null);
          // A toast, not the note: the view moves to the new chat, which starts with no note.
          toast.show(
            r.setup && !r.setup.ok
              ? {
                  tone: "danger",
                  message: `Worktree ready on ${r.worktree.branch}${copied}${skipped}${warn}, but the setup command failed: ${r.setup.tail.slice(-300)}`,
                }
              : {
                  tone: r.copyWarning ? "danger" : "success",
                  message: `Worktree ready on ${r.worktree.branch}${copied}${skipped}${warn}${r.setup ? `, ran ${r.setup.command} (${r.setup.seconds} s)` : ""}`,
                },
          );
        }
      } catch (e) {
        setNote(
          `Couldn't set up the worktree: ${typeof e === "string" ? e : e instanceof Error ? e.message : "unknown error"}`,
        );
        return;
      } finally {
        wtBusyRef.current = false;
        setWtBusy(false);
      }
    }
    await sendChecked(
      pcLocal,
      (text) => {
        // The chat really starts now: only from here may the Worktree choice reset (T-101).
        wtReadyRef.current = null;
        setWtChoice({ on: false, base: null });
        const key = startNewChat(
          picks.tool,
          picks.model,
          local ? null : effort,
          folder,
          composer.outgoing(text),
          mode,
          local,
          newTeam,
        );
        // A queued new chat (T-047) that sends after the user opened another chat starts in the
        // background (it shows in the sidebar) instead of pulling them away.
        if (activeChatKeyRef.current !== null) return;
        pendingKeyRef.current = key;
        setPendingKey(key);
      },
      pcLocal !== null,
    );
  };
  /** Puts a message that couldn't go out in the message box, under anything typed there. */
  const keepInBox = (text: string) => {
    if (!aliveRef.current || activeChatKeyRef.current !== currentChatKey) return;
    setDraft((d) => (d.includes(text) ? d : d.trim() ? `${d}\n\n${text}` : text));
  };

  /** The owner's choice on the budget card (T-144): settles the handoffs, then sends the message
   * the core wrote for it, after a reset for "fresh". One that can't go out lands in the message
   * box, since the handoffs then live only there. */
  const chooseBudget = async (choice: TeamBudgetChoice) => {
    if (!chat) return;
    if (choice !== "dismiss" && retryBlocked) throw retryBlocked;
    if (choice === "fresh" && workers > 0) throw "Stop this chat's background tasks first: a fresh start ends them.";
    const text = await chooseTeamBudget(chat, choice);
    if (choice === "dismiss") return;
    let sent: boolean;
    if (choice === "fresh") sent = await handleResetWithHandoff(false, false, text);
    else if (workers > 0) sent = await steerIntoWorkers(text);
    else {
      const go = (t: string) => void sendMessage(chat, t, mode);
      sent = await sendTextChecked(text, activePcLocal, false, go, activePcLocal !== null);
    }
    if (!sent) keepInBox(text);
  };

  /** Starts the chat over in a new session with a handoff. A new session ends the old process's
   * background workers, so with any running it asks first (T-127); `endWorkers` once confirmed. */
  const handleResetWithHandoff = async (endWorkers = false, fromSlash = false, message = ""): Promise<boolean> => {
    if (!chat || running || chatWt?.removed || !contextInfo?.canReset) return false;
    if (workers > 0 && !endWorkers) {
      setEndWorkersAsk({ kind: "reset", fromSlash });
      return false;
    }
    const activeTool = transcript?.tool ?? chat.tool;
    const src = activeSource;
    const engine: Engine | null = src ? (transcript?.engine ?? (activeTool === "hub" ? "plain" : "claudeCode")) : null;
    const fallbackModel =
      activeTool === "antigravity"
        ? (newChat.catalog?.antigravity[0]?.id ?? "gemini-4-hydrogen")
        : activeTool === "claudeCode"
          ? (newChat.catalog?.claude[0]?.id ?? "sonnet")
          : activeTool === "codex"
            ? (newChat.catalog?.codex[0]?.id ?? "")
            : "";
    const model = activeModel || fallbackModel;
    if (!model) return false;
    const agyFam = activeTool === "antigravity" && !src ? matchModel(newChat.catalog?.antigravity ?? [], model) : null;
    const effort: Effort | null = agyFam
      ? fitEffort(agyFam, transcript?.effort ?? "medium")
      : (transcript?.effort ?? null);
    const target: SwitchTarget = {
      tool: src ? (engine === "plain" ? "hub" : "claudeCode") : activeTool,
      model,
      effort,
      source: src,
      engine,
    };
    const pcLocal = src && ON_THIS_PC.includes(src) ? { source: src, model } : null;
    // A message of its own (T-144) leaves what the owner is typing alone.
    const typedDraft = message ? "" : draft.trim();
    const promptText =
      message ||
      typedDraft ||
      "Acknowledge briefly that you have the handoff context and are ready for my next message.";
    setContextBusy("reset");
    let started = false;
    const sent = await sendTextChecked(
      promptText,
      pcLocal,
      Boolean(typedDraft),
      (text) => {
        started = true;
        if (fromSlash) {
          addCard(chatKey(chat), {
            tone: "info",
            command: "/handoff",
            text: "Carrying this chat into a new one with a handoff summary.",
          });
        }
        setPendingSwitch(null);
        void switchChat(chat, target, "handoff", text, mode, adoptSwitchedChat, undefined, true, () => {
          restoreSwitch(null, typedDraft ? text : null)();
          if (message) keepInBox(message);
        });
      },
      false,
    );
    if (!started && aliveRef.current) setContextBusy((b) => (b === "reset" ? null : b));
    return sent;
  };

  // Goes through sendTextChecked like a normal send (in-flight guard, Ollama/Strata readiness).
  // Sending `/compact` starts a new turn, so with background workers running it asks first (T-127).
  const handleCompactContext = async (endWorkers = false, fromSlash = false) => {
    if (!chat || running || chatWt?.removed || !contextInfo?.canCompact) return;
    if (workers > 0 && !endWorkers) return setEndWorkersAsk({ kind: "compact", fromSlash });
    const local =
      activeSource && ON_THIS_PC.includes(activeSource) && activeModel
        ? { source: activeSource, model: activeModel }
        : null;
    setContextBusy("compact");
    let started = false;
    await sendTextChecked(
      "/compact",
      local,
      false,
      (text) => {
        started = true;
        setContextBusy("compact");
        if (fromSlash) {
          const id = addCard(chatKey(chat), {
            tone: "info",
            command: "/compact",
            text: "Compacting this chat's context. Claude Code summarises the earlier turns.",
            running: true,
          });
          compactCardRef.current = { id, before: contextInfo?.usedTokens ?? 0, seen: true };
        }
        void sendMessage(chat, text, mode);
      },
      local !== null,
    );
    if (!started && aliveRef.current) setContextBusy((b) => (b === "compact" ? null : b));
  };

  // Clear Reset/Compact busy label only after the initiated run actually finishes (or when chat switches).
  const contextBusyRunningRef = useRef(false);
  useEffect(() => {
    if (!contextBusy) {
      contextBusyRunningRef.current = false;
      return;
    }
    if (running) {
      contextBusyRunningRef.current = true;
    } else if (contextBusyRunningRef.current) {
      contextBusyRunningRef.current = false;
      setContextBusy(null);
    }
  }, [contextBusy, running]);

  const contextHandlersRef = useRef({
    refresh: () => {},
    reset: () => {},
    compact: () => {},
    viewHandoff: () => {},
  });
  contextHandlersRef.current = {
    refresh: () => {
      setContextRefreshing(true);
      setContextRefreshTick((t) => t + 1);
    },
    reset: () => void handleResetWithHandoff(),
    compact: () => void handleCompactContext(),
    viewHandoff: () => {
      if (!contextInfo) return;
      setViewHandoff({ text: contextInfo.handoffText, tokens: contextInfo.handoffTokens });
    },
  };

  // A chat whose worktree was removed is read-only (T-101).
  const readOnlyReason = chatWt?.removed ? "This chat's worktree was removed, so it can't continue." : null;

  const onChatContextRef = useRef(onChatContextChange);
  onChatContextRef.current = onChatContextChange;
  useEffect(() => {
    if (!chat || !contextInfo) {
      onChatContextRef.current?.(null);
      return;
    }
    // Handlers act on the latest chat via the ref, so ignore a click from a card of another chat.
    const forThisChat = (f: () => void) => {
      if (activeChatKeyRef.current === chatKey(chat)) f();
    };
    onChatContextRef.current?.({
      info: contextInfo,
      spend,
      running,
      refreshing: contextRefreshing,
      resetting: contextBusy === "reset",
      compacting: contextBusy === "compact",
      readOnlyReason,
      onRefresh: () => forThisChat(() => contextHandlersRef.current.refresh()),
      onReset: () => forThisChat(() => contextHandlersRef.current.reset()),
      onCompact: () => forThisChat(() => contextHandlersRef.current.compact()),
      onViewHandoff: () => forThisChat(() => contextHandlersRef.current.viewHandoff()),
    });
  }, [chat, contextInfo, spend, running, contextRefreshing, contextBusy, readOnlyReason]);

  useEffect(() => () => onChatContextRef.current?.(null), []);

  // Composer extras (T-089): attachments, `/` commands, `@` files, drafts and the mic live in
  // composer/. The Hub commands run the same actions the context panel offers.
  const compactCardRef = useRef<{ id: number; before: number; seen: boolean } | null>(null);
  const contextInfoRef = useRef(contextInfo);
  contextInfoRef.current = contextInfo;
  useEffect(() => {
    const p = compactCardRef.current;
    if (!p || !currentChatKey) return;
    if (contextBusy === "compact") {
      p.seen = true;
      return;
    }
    if (!p.seen) return;
    compactCardRef.current = null;
    const cardChat = currentChatKey;
    updateCard(cardChat, p.id, { running: false, tone: "success", text: "Compact finished." });
    const t = window.setTimeout(() => {
      const after = contextInfoRef.current?.usedTokens;
      if (after !== undefined && p.before > 0 && after < p.before) {
        updateCard(cardChat, p.id, {
          text: `Context went from ${formatTokens(p.before)} to ${formatTokens(after)} tokens.`,
        });
      }
    }, 1500);
    return () => window.clearTimeout(t);
  }, [contextBusy, currentChatKey]);
  const hubActions: Record<string, HubAction> = chat
    ? {
        compact: {
          blocked: running
            ? "Wait for the reply to finish, then try again."
            : chatWt?.removed
              ? "This chat's worktree was removed, so it can't continue."
              : !contextInfo?.canCompact
                ? "This chat can't be compacted from here."
                : null,
          run: () => void handleCompactContext(false, true),
        },
        handoff: {
          blocked: running
            ? "Wait for the reply to finish, then try again."
            : chatWt?.removed
              ? "This chat's worktree was removed, so it can't continue."
              : !contextInfo?.canReset
                ? "This chat can't be carried over from here."
                : null,
          run: () => void handleResetWithHandoff(false, true),
        },
        clear: {
          blocked: running
            ? "Wait for the reply to finish, then try again."
            : queuedHere
              ? "A message is waiting to send. Wait for it, then try again."
              : chat.tool !== "claudeCode" && chat.tool !== "hub"
                ? "Only Claude Code and Hub chats can be cleared."
                : null,
          // Asks first; on yes the chat's saved messages are deleted for good and a fresh chat
          // opens in the same folder (the new-chat screen starts in the last chat's folder).
          run: () => {
            setClearError(null);
            setClearOpen(true);
          },
        },
        context: {
          blocked: contextInfo ? null : "The context breakdown isn't loaded yet.",
          run: () => {
            addCard(chatKey(chat), { tone: "info", command: "/context", text: "Opened the context breakdown." });
            setContextDialogOpen(true);
          },
        },
      }
    : {};
  const composer = useComposer({
    chatKey: currentChatKey,
    tool: chat ? chat.tool : newChat.picks.tool,
    folder: chat ? chat.folder : newChat.picks.folder,
    attachBlocked: (chat ? chat.tool === "hub" : newChat.engine === "plain")
      ? "Plain chats have no file tools, so they can't open attachments."
      : null,
    draft,
    setDraft,
    hub: hubActions,
    onNote: setNote,
  });

  const contextPanelState: ChatContextPanelState | null =
    chat && contextInfo
      ? {
          info: contextInfo,
          spend,
          running,
          refreshing: contextRefreshing,
          resetting: contextBusy === "reset",
          compacting: contextBusy === "compact",
          readOnlyReason,
          onRefresh: () => contextHandlersRef.current.refresh(),
          onReset: () => contextHandlersRef.current.reset(),
          onCompact: () => contextHandlersRef.current.compact(),
          onViewHandoff: () => contextHandlersRef.current.viewHandoff(),
        }
      : null;

  const stopKey = chat ?? pendingKey;

  const currentTarget = chat ? { tool: chat.tool, model: activeModel, source: activeSource } : null;
  const pendingSource =
    (pendingSwitch?.source && newChat.catalog?.local.find((s) => s.id === pendingSwitch.source)) || null;
  const pendingEngine =
    pendingSource && pendingSwitch
      ? pendingSwitch.engine && pendingSource.engines.includes(pendingSwitch.engine)
        ? pendingSwitch.engine
        : (pendingSource.engines[0] ?? "plain")
      : null;

  const pickOpenModel = (tool: ChatTool, f: ModelFamily) => {
    const lists = newChat.catalog;
    const listed = tool === "claudeCode" ? lists?.claude : tool === "antigravity" ? lists?.antigravity : lists?.codex;
    if (
      currentTarget &&
      !currentTarget.source &&
      currentTarget.tool === tool &&
      matchModel(listed ?? [f], currentTarget.model)?.id === f.id &&
      f.efforts.length <= 1
    ) {
      setPendingSwitch(null);
      return;
    }
    setPendingSwitch({
      tool,
      model: f.id,
      effort: fitEffort(f, pendingSwitch?.effort ?? "medium"),
      source: null,
      engine: null,
    });
  };

  const pickOpenLocal = (sourceId: LocalSourceId, f: ModelFamily) => {
    const src = newChat.catalog?.local.find((s) => s.id === sourceId);
    const sameLocal =
      currentTarget?.source === sourceId && matchModel(src?.models ?? [f], currentTarget.model)?.id === f.id;
    if (sameLocal && (src?.engines.length ?? 0) <= 1) {
      setPendingSwitch(null);
      return;
    }
    const activeEng: Engine = chat?.tool === "hub" ? "plain" : "claudeCode";
    const defaultEng = sameLocal
      ? activeEng
      : src && src.engines.includes("claudeCode")
        ? "claudeCode"
        : (src?.engines[0] ?? "plain");
    setPendingSwitch({
      tool: defaultEng === "plain" ? "hub" : "claudeCode",
      model: f.id,
      effort: null,
      source: sourceId,
      engine: defaultEng,
    });
  };

  const blocks = groupReplies(transcript?.messages ?? [], live.items, live.run !== null);
  const lastLive = live.items[live.items.length - 1];
  // Task list (T-048): this session's live list; on open, the transcript's only while unfinished
  // (an old, finished plan stays hidden); none once a new message was sent until the run reports one.
  const transcriptTasks = transcript?.tasks?.some((t) => t.status !== "completed") ? transcript.tasks : undefined;
  const taskSource = live.tasks === undefined ? transcriptTasks : live.tasks;
  const shownTasks = taskSource && taskSource.length > 0 ? taskSource : null;
  // A finished list leaves its pinned spot for the reply that did the work (T-149).
  const tasksFinished = !!chat && !running && !!shownTasks && shownTasks.every((t) => t.status === "completed");
  const onTasksRef = useRef(onTasksChange);
  onTasksRef.current = onTasksChange;
  useEffect(() => {
    onTasksRef.current?.(shownTasks);
  }, [shownTasks]);
  useEffect(() => () => onTasksRef.current?.(null), []);
  const quotaErrorText = lastLive?.kind === "failed" && isQuotaError(lastLive.error) ? lastLive.error : null;
  const inferredModelForQuota = activeModel || (activeModelLabel.toLowerCase().includes("claude") ? "claude" : "");
  const activeQuota = chat && !activeSource ? quotaForTarget(quotas, chat.tool, inferredModelForQuota, null) : null;
  const warnThreshold = appSettings?.quotaWarnPct ?? null;
  const isLowQuota =
    chat !== null &&
    !pendingSwitch &&
    activeQuota !== null &&
    warnThreshold !== null &&
    activeQuota.remainingPct <= warnThreshold;
  const calloutDismissKey = chat
    ? quotaErrorText !== null
      ? `fail:${chatKey(chat)}:${live.items.length}`
      : isLowQuota
        ? `warn:${chatKey(chat)}:${warnThreshold}`
        : null
    : null;
  const calloutVisible = calloutDismissKey !== null && dismissedWarnKey !== calloutDismissKey;
  const fallbackPoolToExclude =
    activeQuota?.poolName ??
    (chat?.tool === "claudeCode"
      ? "Claude"
      : chat?.tool === "antigravity"
        ? inferredModelForQuota.toLowerCase().includes("claude") || inferredModelForQuota.toLowerCase().includes("gpt")
          ? "Claude / GPT"
          : "Gemini"
        : null);
  const fallback = calloutVisible ? pickBestFallback(quotas, newChat.catalog, fallbackPoolToExclude) : null;

  const handoffStatusText = !handoffInfo
    ? "Reading handoff…"
    : handoffInfo.handoffFile
      ? `Using ${handoffInfo.handoffFile}${handoffInfo.updatedMs ? ` · updated ${formatAgeAgo(handoffInfo.updatedMs)}` : ""}`
      : handoffInfo.status === "updating"
        ? "Updating handoff…"
        : handoffInfo.status === "none"
          ? "No handoff yet"
          : handoffInfo.isSwitchBack
            ? `Resumes its own session${handoffInfo.updatedMs ? ` · updated ${formatAgeAgo(handoffInfo.updatedMs)}` : ""}`
            : handoffInfo.updatedMs
              ? `Handoff ready · updated ${formatAgeAgo(handoffInfo.updatedMs)}`
              : "Handoff preview · verbatim";

  const switchFooter = (
    <div className="sticky -bottom-1 -mx-1 mt-1 bg-surface-overlay px-1 pb-1">
      <MenuSeparator />
      <MenuNote>Carry this chat over as</MenuNote>
      <div className="px-2 pb-1">
        <Segmented
          size="sm"
          aria-label="Carry this chat over as"
          value={switchCarry}
          onChange={setSwitchCarry}
          options={[
            {
              value: "handoff",
              label: handoffInfo ? `Handoff · ${formatTokens(handoffInfo.tokensEst)} tokens` : "Handoff",
            },
            {
              value: "full",
              label: handoffInfo
                ? `Full history · ${formatTokens(handoffInfo.fullHistoryTokensEst)} tokens`
                : "Full history",
            },
          ]}
        />
      </div>
      <div className="flex items-center gap-1 px-2 pt-0.5 pb-1 text-[11px] text-text-muted">
        <span className="min-w-0 truncate">{handoffStatusText}</span>
        {handoffInfo?.text && (
          <>
            <span aria-hidden="true">·</span>
            <MenuViewHandoffButton
              onView={() => setViewHandoff({ text: handoffInfo.text, tokens: handoffInfo.tokensEst })}
            />
          </>
        )}
      </div>
    </div>
  );

  const modelControlProps = buildModelControlProps({
    chat,
    newChat,
    transcript,
    pendingSwitch,
    setPendingSwitch,
    activeModel,
    activeSource,
    activeModelLabel,
    pendingEngine,
    pickOpenModel,
    pickOpenLocal,
    footer: switchFooter,
    triggerRef: modelButtonRef,
  });
  // The message box grows with what is typed, up to its maximum height, then scrolls inside.
  useEffect(() => {
    const ta = composer.textareaRef.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${ta.scrollHeight}px`;
  }, [draft, composer.textareaRef]);
  useApplyKeepAlive({
    chatKey: currentChatKey,
    source: chat ? activeSource : newChat.picks.source,
    model: chat ? activeModel : newChat.picks.model,
    claudeCodeEngine: chat ? chat.tool === "claudeCode" : newChat.engine === "claudeCode",
    running,
    doneCount: live.doneCount,
  });

  return (
    <main
      data-area="chat"
      className="relative flex min-h-0 flex-col bg-bg"
      onScrollCapture={onFeedScroll}
      onClickCapture={noteToggle}
    >
      {find.open && (
        <FindBar
          className="absolute top-16 right-5 z-20"
          value={find.query}
          onChange={find.setQuery}
          current={find.current}
          total={find.total}
          onStep={find.step}
          onClose={find.close}
        />
      )}
      <ReadingLayer rootRef={feedRef} resetKey={currentChatKey} />
      <header className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-6">
        <div className="flex min-w-0 flex-col">
          <span className="truncate text-title text-text">
            {chat ? chat.title : blank ? "Cleared chat" : "New chat"}
          </span>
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
          {composer.draftNote}
          {live.run && <RunningTimer startedAt={live.run.startedAt} />}
          {jobFolder && (
            <Button size="sm" icon="jobs" onClick={() => setJobDialogOpen(true)}>
              Start build job
            </Button>
          )}
        </div>
      </header>

      {chat ? (
        <div
          className="hub-chat-text min-h-0 flex-1 overflow-y-auto px-6 pt-6 pb-6"
          // Room for the changed-files bar, so it never covers the end of the transcript.
          style={trayRoom ? { paddingBottom: trayRoom + 24 } : undefined}
        >
          <FolderColumn
            columnRef={feedRef}
            folder={chat.folder ?? null}
            className="hub-chat-column mx-auto flex flex-col gap-4"
            ariaLive="polite"
          >
            {error && <p className="text-danger">{error}</p>}
            {!transcript && !error && !waitingForNew && live.items.length === 0 && (
              <p className="text-text-muted">Loading this chat…</p>
            )}
            {transcript?.truncated && (
              <p className="text-center font-mono text-[11px] text-text-muted">Older messages aren't shown.</p>
            )}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg border border-line bg-surface-card px-3.5 py-2.5 text-text-tertiary">
                Earlier messages of this chat stay in {toolName}; the hub can't read them.
                {transcript.canContinue && " New replies show here."}
              </p>
            )}
            {/* One fold per reply: its thoughts and progress texts; tool steps stay left out (T-026, T-062, T-097). */}
            <ChatTranscript
              blocks={blocks}
              chat={chat}
              loading={!transcript && !waitingForNewTranscript}
              doneTasks={tasksFinished ? { atMs: live.tasksAt ?? 0, tasks: shownTasks } : null}
              toolName={toolName}
              chatId={chat.id}
              runStartedAt={live.run?.startedAt ?? null}
              onViewHandoff={setViewHandoff}
              stepsRequest={stepsRequest}
              onNewestFoldOpen={setNewestFoldOpen}
              onAnswerQuestion={canAnswer ? stableAnswer : undefined}
            />
            <TeamBudgetCard
              key={`budget:${chatKey(chat)}`}
              chat={chat}
              leadName={activeModelLabel}
              blocked={retryBlocked}
              canReset={!!contextInfo?.canReset}
              onChoose={chooseBudget}
            />
            <QuestionCards chatId={chat.id} runStartedAt={live.run?.startedAt ?? null} foldAnswered />
            <ApprovalCards chatId={chat.id} runStartedAt={live.run?.startedAt ?? null} foldDecided />
            {live.run && (
              <WorkingIndicator
                startedAt={live.run.startedAt}
                items={live.items}
                runId={live.run.id}
                waiting={asked}
                onShowSteps={showSteps}
                foldOpen={newestFoldOpen}
              />
            )}
            <TimedOutLines
              chatId={chat.id}
              retryBlocked={retryBlocked}
              onRetry={retryDenied}
              onChangeTimeout={onChangeApprovalTimeout}
            />
            {queuedHere && queued && <QueuedMessage queued={queued} {...queuedActions} />}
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
            <CommandCards chatKey={chatKey(chat)} />
            <div ref={end} />
          </FolderColumn>
        </div>
      ) : pendingKey || queuedHere ? (
        <div className="hub-chat-text min-h-0 flex-1 overflow-y-auto px-6 py-6">
          <div className="hub-chat-column mx-auto flex flex-col gap-4" aria-live="polite">
            <TranscriptBlocks
              blocks={blocks}
              toolName={TOOL_NAME[newChat.picks.tool]}
              chatId={null}
              runStartedAt={live.run?.startedAt ?? null}
              onViewHandoff={setViewHandoff}
              stepsRequest={stepsRequest}
              onNewestFoldOpen={setNewestFoldOpen}
            />
            <QuestionCards chatId={null} runStartedAt={live.run?.startedAt ?? null} foldAnswered />
            <ApprovalCards chatId={null} runStartedAt={live.run?.startedAt ?? null} foldDecided />
            {live.run && (
              <WorkingIndicator
                startedAt={live.run.startedAt}
                items={live.items}
                runId={live.run.id}
                waiting={asked}
                onShowSteps={showSteps}
                foldOpen={newestFoldOpen}
              />
            )}
            <TimedOutLines
              chatId={null}
              retryBlocked="Retry once this chat has its first reply."
              onRetry={() => {}}
              onChangeTimeout={onChangeApprovalTimeout}
            />
            {queuedHere && queued && <QueuedMessage queued={queued} {...queuedActions} />}
            <div ref={end} />
          </div>
        </div>
      ) : (
        // The gutter on both sides keeps Home as wide as the message box, scrolling or not.
        <div className="min-h-0 flex-1 [scrollbar-gutter:stable_both-edges] overflow-y-auto px-3.5 py-6">
          {blank ? (
            <div className="flex h-full flex-col items-center justify-center gap-1 text-center">
              <p className="text-title text-text">Chat cleared</p>
              <p className="text-text-muted">The agent has no memory of it. Start a new task below.</p>
            </div>
          ) : (
            <HomeOverview
              jobs={jobs}
              home={home}
              folder={newChat.picks.folder}
              paused={pausedPlan(quotas, newChat.picks.tool, newChat.picks.model, newChat.picks.source)}
              onPickModel={() => modelButtonRef.current?.click()}
              onOpenChat={onOpenChat}
              onNewChatIn={(folder) => {
                if (wtBusyRef.current) return;
                newChat.setPicks((p) => ({ ...p, folder }));
                composer.textareaRef.current?.focus();
              }}
            />
          )}
        </div>
      )}

      <div className="mx-auto w-full max-w-[840px] px-6 pb-5">
        {shownTasks && !tasksFinished && <ChatTasks tasks={shownTasks} running={running} />}
        {calloutVisible && chat && (
          <Callout tone="warning" className="mb-2">
            <div className="space-y-2">
              <p className="text-[12px] text-text">
                {(() => {
                  const resetNote = formatResetLabel(activeQuota?.resetsAt ?? null);
                  if (quotaErrorText !== null) {
                    return `${activeQuota?.poolName ?? toolName} hit a quota or rate limit${
                      resetNote ? ` (${resetNote})` : ""
                    }.${handoffInfo?.status === "ready" ? " A handoff of this chat is ready." : ""}`;
                  }
                  if (activeQuota) {
                    return `${activeQuota.poolName} has ${Math.round(activeQuota.remainingPct)}% of its ${activeQuota.windowLabel} left${
                      resetNote ? ` (${resetNote})` : ""
                    }.${handoffInfo?.status === "ready" ? " A handoff of this chat is ready." : ""}`;
                  }
                  return "";
                })()}
              </p>
              <div className="flex flex-wrap items-center gap-1.5">
                {fallback && (
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={running}
                    onClick={() => {
                      if (running) return;
                      // Dismiss only once the send actually starts (sendTextChecked can return silently).
                      const dismiss = () => setDismissedWarnKey(calloutDismissKey);
                      const local =
                        fallback.target.source && ON_THIS_PC.includes(fallback.target.source)
                          ? { source: fallback.target.source, model: fallback.target.model }
                          : null;
                      const afterSwitch = cloudUnloadAfterSwitch(local);
                      if (quotaErrorText !== null && live.lastPrompt) {
                        void sendTextChecked(
                          live.lastPrompt,
                          local,
                          false,
                          (text) => {
                            dismiss();
                            setPendingSwitch(null);
                            void switchChat(
                              chat,
                              fallback.target,
                              "handoff",
                              text,
                              mode,
                              adoptSwitchedChat,
                              afterSwitch,
                              false,
                              restoreSwitch(fallback.target, null),
                            );
                          },
                          local !== null,
                        );
                      } else if (draft.trim()) {
                        void sendChecked(
                          local,
                          (text) => {
                            dismiss();
                            setPendingSwitch(null);
                            void switchChat(
                              chat,
                              fallback.target,
                              switchCarry,
                              text,
                              mode,
                              adoptSwitchedChat,
                              afterSwitch,
                              false,
                              restoreSwitch(fallback.target, text),
                            );
                          },
                          local !== null,
                        );
                      } else {
                        dismiss();
                        setPendingSwitch(fallback.target);
                      }
                    }}
                  >
                    Continue on {fallback.label} · {Math.round(fallback.remainingPct)}% left
                  </Button>
                )}
                <Button size="sm" onClick={() => modelButtonRef.current?.click()}>
                  Pick another model
                </Button>
                <Button size="sm" onClick={() => setDismissedWarnKey(calloutDismissKey)}>
                  Keep going on {activeModelLabel}
                </Button>
              </div>
            </div>
          </Callout>
        )}
        {note && (
          <p className="pb-1.5 text-[12px] text-text-muted" role="status">
            {note}
          </p>
        )}
        <ChangedFilesDock
          stateKey={chat ? `${chat.tool}:${chat.id}` : "new"}
          folder={chat?.folder ?? null}
          items={live.items}
          running={running}
          onDraft={(t) => setDraft((d) => (d ? `${d}\n\n${t}` : t))}
          onRoomChange={setTrayRoom}
        >
          {!running && transcript && !transcript.canContinue && transcript.tool === "antigravity" ? (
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
          ) : !running && transcript && !transcript.canContinue ? (
            <p
              className="rounded-xl border border-line-strong bg-surface-card px-4 py-3 text-text-tertiary"
              role="note"
            >
              {`Replying in ${toolName} chats from the hub isn't available yet. Continue it in ${toolName}.`}
            </p>
          ) : (
            <>
              {chat && (
                <FollowUpList
                  items={followUps.items}
                  paused={followUps.paused}
                  canSteerNow={canSteer && running && !chatWt?.removed}
                  onEdit={editFollowUp}
                  onRemove={(item) => currentChatKey && removeFollowUp(currentChatKey, item.id)}
                  onSteerNow={steerFollowUpNow}
                />
              )}
              <div
                data-composer
                className="relative rounded-xl border border-line-strong bg-surface-card px-3 pt-3 pb-2.5 transition-[border-color,box-shadow] duration-[120ms] focus-within:border-accent focus-within:shadow-focus"
                {...composer.dropProps}
              >
                {composer.popup}
                {/* Where and how (T-096, layout A): folder, branch, permission and plan usage. The row shortens
                its text, then turns labels into icons, so nothing is ever cut mid-word. */}
                <FitRow
                  max={TOP_ROW.max}
                  className="mb-2 hidden items-center gap-1 border-b border-line pb-2 has-[button]:flex"
                >
                  {chat ? (
                    <>
                      {chat.folder && (
                        <ChatFolderMenu
                          folder={chatWt?.repo ?? chat.folder}
                          label={
                            chatWt ? "Worktree of" : chat.tool === "hub" && !pendingSwitch ? "Filed under" : "Runs in"
                          }
                        />
                      )}
                      {/* Only where the chat really runs in the folder: a Hub chat is just filed under it, and
                      switching its branch would change files the chat never touches. */}
                      {chat.folder &&
                        (pendingSwitch ? pendingEngine !== "plain" : chat.tool !== "hub") &&
                        (chatWt ? (
                          <WorktreeMenu
                            key={chatWt.path}
                            worktree={chatWt}
                            disabled={running || workers > 0}
                            refreshKey={live.doneCount}
                          />
                        ) : (
                          <BranchPicker folder={chat.folder} disabled={running} refreshKey={live.doneCount} />
                        ))}
                      {/* A Hub chat is plain text, so there is nothing to permit (T-035). */}
                      {(pendingSwitch ? pendingEngine !== "plain" : chat.tool !== "hub") && (
                        <PermissionPicker
                          mode={mode}
                          onChange={(m) => {
                            setMode(m);
                            saveMode(chat, m);
                          }}
                        />
                      )}
                    </>
                  ) : (
                    <>
                      <FolderPicker
                        folder={newChat.picks.folder}
                        onChange={(f) => {
                          if (wtBusyRef.current) return;
                          newChat.setPicks((p) => ({ ...p, folder: f }));
                        }}
                      />
                      {newChat.picks.folder && (
                        <BranchPicker
                          folder={newChat.picks.folder}
                          disabled={running || wtBusy}
                          worktree={
                            newChat.engine === "plain"
                              ? undefined
                              : {
                                  on: wtChoice.on,
                                  base: wtChoice.base,
                                  onToggle: () => setWtChoice((c) => ({ ...c, on: !c.on })),
                                  onBase: (b) => {
                                    if (wtReadyRef.current && wtReadyRef.current.base !== b) wtReadyRef.current = null;
                                    setWtChoice({ on: true, base: b });
                                  },
                                }
                          }
                        />
                      )}
                      {/* Plain chat has no tools, so nothing to permit (T-033). */}
                      {newChat.engine !== "plain" && <PermissionPicker mode={mode} onChange={setMode} />}
                    </>
                  )}
                  <div className="flex-1" />
                  <UsageDialButton
                    quotas={quotas}
                    tool={chat ? (pendingSwitch?.tool ?? chat.tool) : newChat.picks.tool}
                    model={chat ? (pendingSwitch?.model ?? inferredModelForQuota) : newChat.picks.model}
                    source={chat ? (pendingSwitch ? pendingSwitch.source : activeSource) : newChat.picks.source}
                  />
                </FitRow>
                {workers > 0 && (
                  <p className="flex items-center gap-1.5 px-1 pb-1 text-[11px] text-text-muted" role="status">
                    <StatusDot status="running" />
                    <span>
                      <span className="font-medium text-text-secondary">
                        {workers === 1 ? "1 worker still running." : `${workers} workers still running.`}
                      </span>{" "}
                      Your message goes to Claude alongside them.
                    </span>
                  </p>
                )}
                {composer.chips}
                <div className="relative">
                  <textarea
                    ref={composer.textareaRef}
                    rows={1}
                    value={draft}
                    onChange={(e) => {
                      composer.onChange(e);
                      setDraft(e.target.value);
                      setNote(null);
                      setSuggestion(null);
                    }}
                    onSelect={composer.onCaret}
                    onPaste={composer.onPaste}
                    aria-describedby={ghost ? "chat-suggestion" : undefined}
                    disabled={!!chatWt?.removed}
                    onKeyDown={(e) => {
                      // T-101: Tab takes the suggestion into the box (never sends it); Esc hides it.
                      if (
                        ghost &&
                        e.key === "Tab" &&
                        !e.shiftKey &&
                        !e.ctrlKey &&
                        !e.altKey &&
                        !e.metaKey &&
                        !e.nativeEvent.isComposing
                      ) {
                        e.preventDefault();
                        setDraft(ghost);
                        setSuggestion(null);
                        return;
                      }
                      if (ghost && e.key === "Escape") {
                        setSuggestion(null);
                        return;
                      }
                      if (composer.onKeyDown(e)) return;
                      if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        // Ctrl+Enter queues while a reply runs (T-110); otherwise it sends like Enter.
                        void (chat ? send(e.ctrlKey || e.metaKey ? "queue" : "steer") : start());
                      }
                    }}
                    placeholder={
                      ghost
                        ? ""
                        : chatWt?.removed
                          ? "This chat's worktree was removed, so it can't continue"
                          : asked
                            ? "Waiting for your answer…"
                            : chat && running
                              ? `Message ${toolName} while it works…`
                              : chat
                                ? `Reply in this ${toolName} chat`
                                : "Ask anything, or say what to build"
                    }
                    aria-label={chat ? `Reply in this ${toolName} chat` : "Ask anything, or say what to build"}
                    className="max-h-60 min-h-8 w-full resize-none overflow-y-auto bg-transparent px-1 py-1 text-[14px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none!"
                  />
                  {ghost && (
                    <div className="pointer-events-none absolute inset-x-1 top-1 flex items-center gap-2 text-[14px] text-text-muted">
                      <span aria-hidden="true" className="truncate">
                        {ghost}
                      </span>
                      <kbd
                        aria-hidden="true"
                        className="shrink-0 rounded-sm border border-line-strong bg-surface-sunk px-1.5 font-mono text-[11px] text-text-secondary"
                      >
                        Tab
                      </kbd>
                      <span id="chat-suggestion" className="sr-only">
                        Suggested reply: {ghost}. Press Tab to use it, or Escape to dismiss.
                      </span>
                    </div>
                  )}
                </div>
                {composer.listening}
                {chat && running && (
                  <p className="px-1 text-[11px] text-text-muted">
                    {canSteer
                      ? "Enter to steer · Ctrl+Enter to queue"
                      : `${toolName} reads messages after this reply · Enter to queue`}
                  </p>
                )}
                <FitRow max={BOTTOM_ROW.max} className="mt-1.5 flex items-center gap-1">
                  {composer.attachButtons}
                  <div className="flex-1" />
                  <ModelControl {...modelControlProps} />
                  {stopKey && live.run ? (
                    <>
                      <span
                        className="px-1.5 font-mono text-[11px] text-text-muted tabular-nums"
                        data-fit-hide={BOTTOM_ROW.modelIcon}
                      >
                        {formatTokens(live.run.outputTokens)} tokens
                      </span>
                      <Button size="lg" icon="stop" onClick={() => stopReply(stopKey)}>
                        Stop
                      </Button>
                      {chat && draft.trim() && (
                        <Button
                          variant="primary"
                          size="lg"
                          icon="send"
                          tooltip={canSteer ? "Steer: the reply reads it at its next step (Enter)" : "Queue (Enter)"}
                          onClick={() => void send("steer")}
                        >
                          {canSteer ? "Steer" : "Queue"}
                        </Button>
                      )}
                    </>
                  ) : (
                    <Button
                      variant="primary"
                      size="lg"
                      iconOnly
                      icon="send"
                      aria-label="Send"
                      title="Send (Enter)"
                      disabled={!draft.trim() || wtBusy}
                      onClick={() => void (chat ? send() : start())}
                    />
                  )}
                </FitRow>
              </div>
            </>
          )}
        </ChangedFilesDock>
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
      <Dialog
        open={endWorkersAsk !== null}
        onClose={() => setEndWorkersAsk(null)}
        size="sm"
        title={workers === 1 ? "End 1 running worker?" : `End ${workers} running workers?`}
        description={
          askMode === "reset"
            ? "A reset starts a new session, and that ends:"
            : askMode === "compact"
              ? "Compacting sends a new turn, and that ends:"
              : `${pendingSwitch ? "A model change" : modeChanged ? "A permission change" : "Files"} can't join while background workers run. Sending this starts a new reply, and that ends:`
        }
        footer={
          <>
            <Button variant="ghost" autoFocus onClick={() => setEndWorkersAsk(null)}>
              Wait
            </Button>
            <Button
              variant="danger"
              onClick={() => {
                const then = endWorkersAsk;
                setEndWorkersAsk(null);
                if (then?.kind === "reset") void handleResetWithHandoff(true, then.fromSlash);
                else if (then?.kind === "compact") void handleCompactContext(true, then.fromSlash);
                else if (then?.kind === "send") void send("steer", true);
              }}
            >
              {askMode === "reset"
                ? "End them and reset"
                : askMode === "compact"
                  ? "End them and compact"
                  : "End them and send"}
            </Button>
          </>
        }
      >
        <ul className="ml-4 list-disc text-[12px] text-text-muted">
          {(live.backgroundTasks ?? []).map((t) => (
            <li key={t.id}>{t.description}</li>
          ))}
        </ul>
      </Dialog>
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
      <ChatContextDialog
        open={contextDialogOpen}
        onClose={() => setContextDialogOpen(false)}
        state={contextPanelState}
      />
      <Dialog
        open={viewHandoff !== null}
        onClose={() => setViewHandoff(null)}
        title="Context handoff"
        description={viewHandoff?.tokens !== undefined ? `${formatTokens(viewHandoff.tokens)} tokens` : undefined}
        size="md"
        footer={
          <Button size="sm" onClick={() => setViewHandoff(null)}>
            Close
          </Button>
        }
      >
        <pre className="max-h-[60vh] overflow-y-auto rounded-lg border border-line bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {viewHandoff?.text || "No handoff text recorded."}
        </pre>
      </Dialog>
      <Dialog
        open={clearOpen}
        onClose={() => !clearBusy && setClearOpen(false)}
        title="Clear this chat?"
        description={chat ? `${TOOL_NAME[chat.tool]} · ${chat.title}` : undefined}
        size="sm"
        closeDisabled={clearBusy}
        footer={
          <>
            <Button variant="secondary" disabled={clearBusy} onClick={() => setClearOpen(false)} data-autofocus>
              Cancel
            </Button>
            <Button
              variant="danger"
              icon="trash"
              busy={clearBusy}
              disabled={clearBusy || !chat}
              onClick={() => {
                if (!chat) return;
                setClearBusy(true);
                setClearError(null);
                api
                  .deleteChat(chat.tool, chat.id)
                  .then(() => {
                    setClearOpen(false);
                    // Stay in an empty chat window with the same folder and model, so the next
                    // message starts a new conversation here.
                    const model = activeModel;
                    newChat.setPicks((p) => ({
                      ...p,
                      folder: chat.folder ?? p.folder,
                      ...(chat.tool === "claudeCode" && !activeSource && model ? { tool: chat.tool, model } : {}),
                    }));
                    onCleared?.();
                    onOpenChat(null);
                  })
                  .catch((e: unknown) =>
                    setClearError(
                      typeof e === "string" ? e : "Couldn't clear this chat. Try deleting it from the sidebar.",
                    ),
                  )
                  .finally(() => setClearBusy(false));
              }}
            >
              {clearBusy ? "Clearing…" : "Clear chat"}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <div>
            <Badge tone="danger" icon="trash">
              Permanent delete
            </Badge>
          </div>
          <p className="text-[13px] text-text-secondary">
            Every message in this chat is deleted for good and the agent forgets all of it, which frees the whole
            context window. A fresh chat opens in the same folder.
          </p>
          {clearError && <p className="rounded-md bg-danger-tint px-2.5 py-2 text-[12px] text-danger">{clearError}</p>}
        </div>
      </Dialog>
    </main>
  );
}

function formatAgeAgo(ms: number): string {
  const age = formatAge(ms);
  return age === "now" ? "just now" : `${age} ago`;
}

/** A sent message, with a "Steering" status while a message sent into a running reply is unread (T-110). The file list the hub adds for Claude Code (`withAttachments`) is shown as file
 * chips, not as the instruction text the agent reads. */
function UserBubble({ text, steering = false }: { text: string; steering?: boolean }) {
  const { text: typed, files } = splitAttached(stripHubNote(text));
  return (
    <>
      <div className="max-w-[80%] self-end rounded-xl border border-line-strong bg-surface-raised px-4 py-2.5 text-[14px] break-words text-text">
        {typed && <div className="whitespace-pre-wrap">{typed}</div>}
        {files.length > 0 && (
          <div className={`flex flex-wrap gap-1.5 ${typed ? "mt-2" : ""}`}>
            {files.map((f) => (
              <span
                key={f.path}
                title={f.path}
                className="inline-flex h-7 max-w-full items-center gap-1.5 rounded-md border border-line bg-surface-card px-2 text-[12px] text-text-secondary"
              >
                <Icon
                  name={/\.(png|jpe?g|webp|gif)$/i.test(f.name) ? "image" : "file"}
                  size={12}
                  className="shrink-0"
                />
                <span className="truncate">{f.name}</span>
              </span>
            ))}
          </div>
        )}
      </div>
      {steering && (
        <p className="flex items-center gap-1 self-end text-[11px] text-text-muted">
          <Icon name="clock" size={12} className="shrink-0" />
          Steering · read after the current step
        </p>
      )}
    </>
  );
}

/** A reply's text as the chat draws it (T-121): Codex embed lines become file paths, and a bare
 * question object a model wrote without its fence becomes a question block. */
const replyText = (text: string) => fenceBareQuestions(cleanEmbeds(text), isBareQuestion);

/** An agent's reply, rendered as Markdown (T-026) in the serif voice. */
function Reply({ text, live = false }: { text: string; live?: boolean }) {
  const root = useChatFolder();
  return (
    <StreamingReply.Provider value={live}>
      <ReplyWithFiles
        text={replyText(stripNextPrompt(text, live))}
        root={root}
        className="hub-leading font-voice text-[16px] text-text"
      />
    </StreamingReply.Provider>
  );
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

/** Approval requests of this chat that nobody answered in time (T-065, mockup e). The compact
 * "Denied (no answer)" row says what was denied; the Callout under it says why, with Retry
 * (asks the agent to try the step again), Change timeout (opens Settings on it) and Dismiss.
 * `chatId` null is a new chat whose id hasn't arrived. `retryBlocked` is why a message can't
 * be sent to this chat right now (null when it can): Retry then shows disabled with that reason.
 * Only chats get this line; a build job has no place in the UI to send its worker a message. */
function TimedOutLines({
  chatId,
  retryBlocked,
  onRetry,
  onChangeTimeout,
}: {
  chatId: string | null;
  retryBlocked: string | null;
  onRetry: (text: string) => void;
  onChangeTimeout?: () => void;
}) {
  const { timedOut } = useApprovals();
  const mine = timedOut.filter((t) => t.request.source.kind === "chat" && t.request.source.chatId === chatId);
  return mine.map((item) => {
    const { request } = item;
    const waited = request.expiresAtMs !== null ? clock(request.expiresAtMs - request.createdAtMs) : null;
    const plan = actionNoun(request) === "plan";
    const blocked = item.devRetryBlocked ?? retryBlocked;
    return (
      <div key={request.id} className="flex flex-col gap-2">
        <div className="flex min-w-0 items-center gap-2 font-mono text-[12px] text-warning">
          <Icon name="alert" size={13} className="shrink-0" />
          <span className="shrink-0">Denied (no answer)</span>
          <span className="min-w-0 truncate" title={shortAction(request)}>
            {shortAction(request)}
          </span>
        </div>
        <Callout tone="warning">
          <div className="space-y-1.5">
            <p className="font-medium">{waited ? `Nobody answered in ${waited}.` : "Nobody answered in time."}</p>
            <p className="text-text-secondary">
              {plan
                ? "The agent was told to keep planning. Nothing was changed."
                : "Nothing was changed. The agent was told the request timed out and carried on without it."}
            </p>
            <div className="flex flex-wrap items-center gap-2 pt-1">
              <Button
                size="sm"
                icon="refresh"
                disabled={blocked !== null}
                onClick={() => {
                  onRetry(
                    plan
                      ? "Please present the plan again for my approval."
                      : `Please try the denied step again: ${shortAction(request)}.`,
                  );
                  dismissTimedOut(request.id);
                }}
              >
                Ask the agent to retry
              </Button>
              {onChangeTimeout && (
                <Button size="sm" variant="ghost" icon="clock" onClick={onChangeTimeout}>
                  Change timeout
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={() => dismissTimedOut(request.id)}>
                Dismiss
              </Button>
            </div>
            {blocked && <p className="text-[11px] text-text-muted">{blocked}</p>}
          </div>
        </Callout>
      </div>
    );
  });
}

/** The queued message's bubble and its waiting or "Not sent" line (T-047). Rendered by
 * ChatView under the live items, in an open chat or a new one. */
function QueuedMessage({
  queued,
  onOpenLoad,
  onCancel,
  onRetry,
  onEdit,
}: {
  queued: QueuedSend;
  onOpenLoad: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onEdit: () => void;
}) {
  if (queued.failed) {
    return (
      <div className="flex flex-col items-end gap-2">
        <div className="max-w-[80%] rounded-xl border border-dashed border-line-strong px-4 py-2.5 text-[14px] break-words whitespace-pre-wrap text-text-muted">
          {queued.text}
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2 text-[12px]" role="status">
          <span className="text-danger">Not sent: {queued.failed}</span>
          <Button size="sm" onClick={onRetry}>
            Try again
          </Button>
          <Button size="sm" onClick={onEdit}>
            Edit message
          </Button>
        </div>
      </div>
    );
  }
  return (
    <>
      <UserBubble text={queued.text} />
      <div className="flex flex-wrap items-center gap-2 text-[12px] text-text-muted">
        <WaitingTimer since={queued.since} model={queued.model} />
        <span className="ml-auto flex items-center gap-1">
          <Button variant="ghost" size="sm" onClick={onOpenLoad}>
            Open Load form
          </Button>
          <Button variant="ghost" size="sm" onClick={onCancel}>
            Cancel
          </Button>
        </span>
      </div>
      <p className="-mt-2 text-[12px] text-text-muted">Sends by itself once the model is ready.</p>
    </>
  );
}

/** Pulsing badge with the time spent waiting for a Strata model to load (T-047). */
function WaitingTimer({ since, model }: { since: number; model: string }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <span role="status" className="min-w-0">
      <Badge tone="accent" dot="running">
        Waiting for {model} to load · {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </Badge>
    </span>
  );
}

/** A refusal, stop, failure or cost limit notice of a reply: these stay in the chat because the owner may need to act. */
function NoteLine({ item, toolName }: { item: ReplyNote; toolName: string }) {
  switch (item.kind) {
    case "refused":
      return <ToolLine tool={item.tool} detail={item.detail} refused />;
    case "notice":
      return <p className="text-[13px] text-warning">{item.text}</p>;
    case "stopped":
      return (
        <p className="text-[13px] text-text-tertiary">
          {item.spared
            ? "Stopped. Background tasks keep running."
            : `Stopped. Everything ${toolName} started for this reply was closed.`}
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

/** The newest reply's fold, which "Jump to steps" scrolls to (T-116, T-119). */
const NEWEST_FOLD_ID = "reply-fold-newest";

/** The transcript: the owner's messages, model switch markers and one block per reply (T-097). */
/** A saved chat's transcript, with each reply's subagents and finished task lists (T-149). Called
 * by ChatView; the new-chat view uses TranscriptBlocks directly. */
function ChatTranscript({
  chat,
  doneTasks,
  loading,
  ...props
}: Omit<Parameters<typeof TranscriptBlocks>[0], "workFor"> & {
  chat: ChatRef;
  /** The current task list once it is finished. */
  doneTasks: PastTasks | null;
  /** The history is still being read. */
  loading: boolean;
}) {
  const allSubs = useChatSubagents(chat).filter((s) => s.hub);
  const kept = useLiveChat(chat).pastTasks ?? [];
  // Until the history is here, the replies that own the earlier lists are not on screen, and all of
  // them would pile up on the one reply that is (T-170).
  const pastTasks = loading ? [] : kept;
  const since = props.runStartedAt ?? Infinity;
  const subs = loading ? allSubs.filter((s) => s.startedMs >= since) : allSubs;
  const lists = doneTasks ? [...pastTasks, doneTasks] : pastTasks;
  const subsIn = placeInReplies(props.blocks, subs, (s) => s.startedMs);
  const tasksIn = placeInReplies(props.blocks, lists, (p) => p.atMs);
  return (
    <TranscriptBlocks
      {...props}
      workFor={(key) => <ReplyWork chat={chat} subs={subsIn.get(key) ?? []} taskLists={tasksIn.get(key) ?? []} />}
    />
  );
}

function TranscriptBlocks({
  blocks,
  workFor,
  toolName,
  chatId,
  runStartedAt,
  onViewHandoff,
  stepsRequest,
  onNewestFoldOpen,
  onAnswerQuestion,
}: {
  blocks: Block[];
  /** What a reply started (T-149); absent before the chat exists. */
  workFor?: (replyKey: string) => ReactNode;
  toolName: string;
  chatId: string | null;
  runStartedAt: number | null;
  onViewHandoff: (h: { text: string; tokens?: number }) => void;
  /** Bumped by "Jump to steps" in the Working row: opens the newest reply's fold. */
  stepsRequest: number;
  /** Told whether the newest reply's fold is open (T-119). */
  onNewestFoldOpen: (open: boolean) => void;
  /** Sends a question card's answer (T-121); absent when the chat can't take a message. */
  onAnswerQuestion?: (text: string) => Promise<void>;
}) {
  const newestKey = [...blocks].reverse().find((b) => b.kind === "reply")?.key;
  /** The owner's message after the reply at `i` (model switch markers skipped): its questions' answer. */
  const answerAfter = (i: number): string | null => {
    const next = blocks.slice(i + 1).find((b) => b.kind !== "switch");
    return next?.kind === "user" ? stripHubNote(next.text) : null;
  };
  return (
    <>
      {blocks.map((b, i) =>
        b.kind === "user" ? (
          <UserBubble key={b.key} text={b.text} steering={b.steering} />
        ) : b.kind === "switch" ? (
          <div key={b.key} className="my-1 flex items-center gap-2.5 text-[11px] text-text-muted">
            <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
            <span className="shrink-0">{b.message.text}</span>
            {b.message.handoffText && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onViewHandoff({ text: b.message.handoffText ?? "", tokens: b.message.handoffTokens })}
              >
                View handoff
              </Button>
            )}
            <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
          </div>
        ) : (
          <ReplyView
            key={b.key}
            block={b}
            toolName={toolName}
            chatId={chatId}
            runStartedAt={runStartedAt}
            newest={b.key === newestKey}
            work={workFor?.(b.key)}
            stepsRequest={b.key === newestKey ? stepsRequest : 0}
            onFoldOpen={b.key === newestKey ? onNewestFoldOpen : undefined}
            questionAnswer={answerAfter(i)}
            onAnswerQuestion={b.key === newestKey ? onAnswerQuestion : undefined}
          />
        ),
      )}
    </>
  );
}

/** One reply: its fold (thoughts, progress texts, answered approvals and questions), then the answer, then
 * any refusal or failure. The newest reply's fold stays open once it is done (T-116). */
function ReplyView({
  block,
  toolName,
  chatId,
  runStartedAt,
  newest,
  work,
  stepsRequest,
  onFoldOpen,
  questionAnswer,
  onAnswerQuestion,
}: {
  block: Extract<Block, { kind: "reply" }>;
  toolName: string;
  chatId: string | null;
  runStartedAt: number | null;
  newest: boolean;
  /** Its subagents and finished task list (T-149). */
  work: ReactNode;
  stepsRequest: number;
  onFoldOpen?: (open: boolean) => void;
  /** The owner's message after this reply, which answers a question card in it (T-121). */
  questionAnswer: string | null;
  onAnswerQuestion?: (text: string) => Promise<void>;
}) {
  const answerText = block.answer?.text ?? "";
  const liveAnswer = Boolean(block.answer?.live && block.running);
  const question = useMemo(
    () => ({
      answer: questionAnswer,
      onAnswer: onAnswerQuestion,
      last: lastQuestionSource(replyText(stripNextPrompt(answerText, liveAnswer))),
    }),
    [questionAnswer, onAnswerQuestion, answerText, liveAnswer],
  );
  const decided = useDecided(chatId, block.running ? runStartedAt : null);
  const answered = useAnsweredQuestions(chatId, block.running ? runStartedAt : null);
  const extra =
    decided.length > 0 || answered.length > 0 ? (
      <>
        {answered.length > 0 && <AnsweredGroup records={answered} />}
        {decided.length > 0 && <DecidedGroup records={decided} />}
      </>
    ) : undefined;
  return (
    <>
      {hasFold(block, decided.length + answered.length) && (
        <ReplyFold
          id={newest ? NEWEST_FOLD_ID : undefined}
          title={foldTitle(block)}
          items={block.steps.map((s): FoldItem => {
            if (s.kind !== "step") return s;
            return { kind: "step", running: s.running, ...foldStepLine(s.tool, s.detail, s.running, s.denied) };
          })}
          running={block.running}
          defaultOpen={newest}
          openRequest={stepsRequest}
          extra={extra}
          onOpenChange={onFoldOpen}
        />
      )}
      {work}
      {block.answer && (
        <div className="flex flex-col gap-0.5">
          {block.answer.modelLabel && <span className="text-[11px] text-text-muted">{block.answer.modelLabel}</span>}
          <ReplyQuestion.Provider value={question}>
            <Reply text={block.answer.text} live={block.answer.live && block.running} />
          </ReplyQuestion.Provider>
        </div>
      )}
      {block.notes.map((n, i) => (
        <NoteLine key={i} item={n} toolName={toolName} />
      ))}
    </>
  );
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

function MenuViewHandoffButton({ onView }: { onView: () => void }) {
  const closeMenu = useMenuClose();
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={() => {
        closeMenu?.();
        onView();
      }}
    >
      View
    </Button>
  );
}

function formatResetLabel(raw: string | null): string | null {
  if (!raw) return null;
  const ms = Date.parse(raw);
  if (!Number.isNaN(ms)) {
    const time = new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
    return `resets at ${time}`;
  }
  return raw;
}

function PermissionPicker({ mode, onChange }: { mode: PermissionMode; onChange: (m: PermissionMode) => void }) {
  const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
  return (
    <Menu
      label="Permissions"
      placement="top-start"
      width={288}
      trigger={(trigger) => (
        <MenuButton
          trigger={trigger}
          icon="shield"
          size="sm"
          tooltip={`Permissions: ${current.label}`}
          aria-label={`Permissions: ${current.label}`}
          fit={{ iconAt: TOP_ROW.permIcon, short: { text: current.short, from: TOP_ROW.permShort } }}
        >
          {current.label}
        </MenuButton>
      )}
    >
      <MenuNote>What the agent may do without asking</MenuNote>
      {MODES.map((m) => (
        <span key={m.mode} className="contents">
          {m.mode === "fullAccess" && <MenuSeparator />}
          <MenuItem checked={m.mode === mode} description={m.hint} onSelect={() => onChange(m.mode)}>
            {m.label}
          </MenuItem>
        </span>
      ))}
    </Menu>
  );
}
