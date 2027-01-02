import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { providerName } from "../lib/providers";
import { api } from "../chats/client";
import { INSERT_INTO_COMPOSER, type InsertIntoComposer } from "../chats/composerEvents";
import { useFindInChat } from "../chats/findInChat";
import { nextPromptOf, stripNextPrompt } from "../chats/nextPrompt";
import { ApprovalCards } from "../approvals/ApprovalCards";
import { QuestionCards } from "./QuestionCards";
import { ReadingLayer } from "./ReadingLayer";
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
  type PlanTask,
  type SwitchCarry,
  type SwitchTarget,
  type Transcript,
} from "../chats/api";
import { isQuotaError, pickBestFallback, quotaForTarget } from "../chats/quotaHelper";
import {
  clearItems,
  onNewChat,
  onRemoteSwitch,
  saveMode,
  savedMode,
  sendMessage,
  startNewChat,
  steerMessage,
  stopReply,
  switchChat,
  useLiveChat,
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
import { BranchPicker, folderNote } from "./BranchPicker";
import { refreshWorktrees, useWorktrees, worktreeFor } from "../chats/worktrees";
import { FitRow } from "./composer/ToolbarRow";
import { BOTTOM_ROW, TOP_ROW } from "./composer/fitRow";
import { ModelControl } from "./ModelControl";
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
import { cancelQueued, queueSend, retryQueued, takeQueuedText, useQueuedSend } from "../chats/queuedSend";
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
import { WorkingIndicator } from "./WorkingIndicator";
import { groupReplies, placeInReplies } from "../chats/replyGroups";
import type { AddedServer } from "../extensions/api";
import { SuggestionCard, useChatSuggestions } from "../extensions/SuggestionCard";
import { chatToolToExtensionTool } from "../extensions/suggest";
import { trimShownByLive } from "../chats/liveTranscript";
import { adoptQuestions, forgetUnscopedQuestions, useApprovals } from "../approvals/store";
import { FolderColumn } from "../files/folderContext";
import { lastQuestionSource } from "../files/questions";
import { formatTokens } from "../lib/format";
import { formatAge, toTimestampMs } from "../lib/time";
import {
  Badge,
  Button,
  Callout,
  Dialog,
  FindBar,
  MenuNote,
  MenuSeparator,
  ProviderMark,
  Segmented,
  StatusDot,
  useMenuClose,
  useToast,
} from "../ui";
import { ChatTranscript, TranscriptBlocks, replyText } from "./chat/ChatTranscript";
import { JumpToLatest, WorkViewSwitch } from "./chat/ChatViewControls";
import { QueuedMessage, TimedOutLines } from "./chat/ChatWaits";
import { PermissionPicker } from "./chat/PermissionPicker";
import { useFollowEnd } from "./chat/useFollowEnd";

/** What a new chat starts on until the owner picks: the project folder, on the branch it is on. */
const NO_CHOICE = { own: false, branch: null };
/** A chat whose own folder was removed (T-101) goes on once it has a branch again (T-228). */
const FOLDER_GONE = "This chat's folder was removed. Pick a branch for it to go on, or start a new chat.";

/** The model leading a chat: its provider or local source, and its name. */
export interface ChatLead {
  provider: string;
  label: string;
}

/** How many more messages one "Load older messages" asks for (T-185). */
const OLDER_STEP = 300;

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
  /** Shows an empty chat instead of the home overview while no chat is open: after /clear, or
   * "new" on the phone, where Home is a screen of its own (T-189). */
  blank?: boolean | "new";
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
  const [mode, setMode] = useState<PermissionMode>("auto");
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
  // T-215: a switch that was sent, shown on the model button until the chat's own data names it. Else
  // the button goes back to the old model while the new session starts, or for the whole first reply
  // when the switch stays in the same session.
  const [sentSwitch, setSentSwitch] = useState<SwitchTarget | null>(null);
  const [switchCarry, setSwitchCarry] = useState<SwitchCarry>("handoff");
  const [handoffInfo, setHandoffInfo] = useState<HandoffInfo | null>(null);
  // The changed-files bar is up over the bottom of the chat, so the transcript leaves room under it (T-097).
  // T-097: pixels the changed-files bar covers above the message box (0 when hidden).
  const [trayRoom, setTrayRoom] = useState(0);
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
  // T-101, T-228: the chat's worktree (if it runs in one), what a new chat starts on, and the
  // next-message suggestion shown in the empty box after a clean reply.
  const worktrees = useWorktrees();
  const chatWt = chat ? worktreeFor(worktrees, chat.folder) : null;
  const [branchChoice, setBranchChoice] = useState<{ own: boolean; branch: string | null }>(NO_CHOICE);
  const [wtBusy, setWtBusy] = useState(false);
  const wtBusyRef = useRef(false);
  // Chats being moved to another branch now: each blocks only its own messages.
  const movingRef = useRef(new Set<string>());
  // Set when /clear changes the new chat's folder: the branch to stay on.
  const keepBranchRef = useRef<{ own: boolean; branch: string | null } | null>(null);
  const newFolderRef = useRef(newChat.picks.folder);
  newFolderRef.current = newChat.picks.folder;
  // A worktree made for this new chat whose first send didn't go through yet (T-101).
  const wtReadyRef = useRef<{ repo: string; base: string; own: boolean; path: string } | null>(null);
  useEffect(() => {
    wtReadyRef.current = null;
    const kept = keepBranchRef.current;
    keepBranchRef.current = null;
    setBranchChoice(kept ?? NO_CHOICE);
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
  // T-110: Claude Code, Antigravity (`agy acp`), Codex (`codex app-server`) and Grok (`grok agent`)
  // take a message into a running reply; every other tool queues. Grok answers it after the current
  // answer (T-230), so its texts don't say the reply reads it on the way. In a switched chat the reply runs on the
  // active segment's tool.
  const steerTool = transcript?.tool ?? chat?.tool;
  const canSteer =
    steerTool === "claudeCode" || steerTool === "antigravity" || steerTool === "codex" || steerTool === "grok";
  const steerAfterReply = steerTool === "grok";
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
  /** The models a tool offers, once the catalog is read. */
  const listedModels = (tool: ChatTool): ModelFamily[] | undefined => {
    const lists = newChat.catalog;
    if (tool === "claudeCode") return lists?.claude;
    if (tool === "antigravity") return lists?.antigravity;
    return tool === "grok" ? lists?.grok : lists?.codex;
  };
  /** A model's name in the menu; undefined until the catalog is read, or for a model it doesn't list. */
  const listedName = (tool: ChatTool, model: string | null | undefined) =>
    model ? matchModel(listedModels(tool) ?? [], model)?.label : undefined;
  // Until the history is read, a chat just started shows what was picked, by its name in the menu
  // (T-215). Codex's and Grok's histories name a model only by its id.
  const savedName =
    (transcript?.tool === "codex" || transcript?.tool === "grok"
      ? listedName(transcript.tool, transcript.model)
      : null) ?? transcript?.modelLabel;
  const pendingName = chat && (listedName(chat.tool, chat.pendingModel) ?? chat.pendingModel);
  const activeModelLabel = chat ? (savedName ?? chat.via ?? (pendingName || providerName(chat.tool))) : "";
  const activeEffort: Effort | null = chat ? (transcript?.effort ?? chat.pendingEffort ?? null) : null;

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
  // T-185: where the shown messages start, per chat, so a reload after a reply keeps what was
  // loaded and another chat starts at the newest. "Load older messages" asks for an earlier start;
  // `n` counts the clicks. `firstKey` keeps the shown blocks' keys when older ones arrive above.
  const loadKey = chatTool && chatId ? `${chatTool}:${chatId}` : "";
  const [wanted, setWanted] = useState({ key: "", from: 0, n: 0 });
  const [shown, setShown] = useState({ key: "", from: 0, n: 0, firstKey: 0 });
  const wantedRef = useRef(wanted);
  wantedRef.current = wanted;
  const shownRef = useRef(shown);
  shownRef.current = shown;
  const shownMessages = useRef<Transcript["messages"]>([]);
  shownMessages.current = transcript?.messages ?? [];
  /** How far above the end of the chat the view was when older messages arrived. */
  const fromEnd = useRef<number | null>(null);
  /** The scrolling box the messages are in, taken from the clicked button. */
  const feed = useRef<Element | null>(null);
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
      // The same thread goes on under a new chat id: what was loaded stays loaded (T-185).
      shownRef.current = { ...shownRef.current, key: `${chat.tool}:${chat.id}` };
      setShown(shownRef.current);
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
              modelLabel: chat.via ?? null,
              source: chat.pendingSource ?? null,
              engine: chat.pendingSource ? (chat.tool === "hub" ? "plain" : "claudeCode") : null,
              effort: chat.pendingEffort ?? null,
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
    setSentSwitch(null);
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
    // A new chat starts on Auto, not on the mode of the chat that was open before (T-209).
    setMode(chat ? savedMode(chat) : "auto");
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

  const [reloadTick, setReloadTick] = useState(0);
  useEffect(() => {
    const onReload = () => {
      if (!runningRef.current) setReloadTick((n) => n + 1);
    };
    window.addEventListener("central-phone-reload", onReload);
    return () => window.removeEventListener("central-phone-reload", onReload);
  }, []);

  // Follow a model switch initiated from another view (phone <-> desktop) on the open chat (T-187).
  const chatRef = useRef(chat);
  chatRef.current = chat;
  const onOpenChatRef = useRef(onOpenChat);
  onOpenChatRef.current = onOpenChat;
  useEffect(
    () =>
      onRemoteSwitch((oldKey, next) => {
        const cur = chatRef.current;
        if (!cur || chatKey(cur) !== oldKey) return;
        adoptedKeyRef.current = chatKey(next);
        onOpenChatRef.current({ ...cur, tool: next.tool, id: next.id });
      }),
    [],
  );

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
    const last = shownRef.current;
    const asked = wantedRef.current;
    const mine = last.key === key;
    const older = mine && asked.key === key && asked.n > last.n;
    const from = mine ? (older ? Math.min(last.from, asked.from) : last.from) : undefined;
    if (runningRef.current && transcriptLoadedKeyRef.current === key && !older) return;
    let alive = true;
    api
      .loadTranscript(chatTool, chatId, from)
      .then((t) => {
        if (!alive) return;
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
        const next_ = clear ? t : trimShownByLive(t, liveItemsRef.current);
        const before = shownRef.current;
        let firstKey = before.key === key ? before.firstKey : 0;
        const start = t.hidden ?? 0;
        if (before.key === key && start < before.from) {
          // The end of the chat is what was already shown, so the difference is what arrived above.
          firstKey -= groupReplies(next_.messages, [], false).length;
          firstKey += groupReplies(shownMessages.current, [], false).length;
          const box = feed.current;
          if (box) fromEnd.current = box.scrollHeight - box.scrollTop;
        }
        setShown({ key, from: start, n: asked.n, firstKey });
        setTranscript(next_);
        if (!stillRunning) setSentSwitch(null);
        if (clear) clearItems({ tool: chatTool, id: chatId });
      })
      .catch((e) => alive && setError(typeof e === "string" ? e : "Couldn't load this chat."));
    return () => {
      alive = false;
    };
  }, [chatTool, chatId, live.doneCount, waitingForNewTranscript, running, wanted.n, reloadTick]);

  // T-185: older messages were added above, so keep the owner's place. Before paint, so no jump.
  useLayoutEffect(() => {
    const box = feed.current;
    if (box && fromEnd.current !== null) box.scrollTop = box.scrollHeight - fromEnd.current;
    fromEnd.current = null;
  }, [transcript]);
  const loadingOlder = wanted.key === loadKey && shown.key === loadKey && wanted.n > shown.n && !error;
  // The browser keeps the messages in place when the error appears above them, so bring it into view.
  const showError = useCallback((el: HTMLElement | null) => el?.scrollIntoView({ block: "nearest" }), []);
  const loadOlder = (e: React.MouseEvent) => {
    feed.current = e.currentTarget.closest(".overflow-y-auto");
    stopFollowing();
    setError(null);
    setWanted((w) => ({ key: loadKey, from: Math.max(0, shown.from - OLDER_STEP), n: w.n + 1 }));
  };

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

  const { end, stopFollowing, feedEvents, away, jumpToLatest } = useFollowEnd({
    openChat: currentChatKey,
    transcript,
    items: live.items,
    jobCount: chatJobs.length,
    askedCount,
  });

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

  // The project a chat in its own worktree belongs to (T-228); the folder itself shows beside it.
  const folderName = (chatWt?.repo ?? chat?.folder)?.split(/[\\/]/).filter(Boolean).pop();
  const toolName = chat ? providerName(chat.tool) : "";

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
  // This chat's message waiting for its Strata model to load (T-047), one per chat (T-180);
  // `go` is the send it runs once the model is ready.
  const queued = useQueuedSend(currentChatKey);
  const queuedHere = queued !== null;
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
    onCancel: () => cancelQueued(currentChatKey),
    onRetry: () => retryQueued(currentChatKey),
    onEdit: () => {
      const text = takeQueuedText(currentChatKey);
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
    setSentSwitch(null);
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
      void steerIntoWorkers(next.text).then((sent) => {
        if (sent) return;
        // It left the queue above, so one that didn't go out is put back (T-180).
        queueFollowUpFirst(key, next.text);
        if (aliveRef.current && activeChatKeyRef.current === key) pauseFollowUps(key, "failed");
      });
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
    ).then((sent) => {
      // Not sent and not waiting (T-180): let it be drained again. Still on this chat, show the
      // list as held; after leaving it, coming back sends it.
      if (sent || drainingRef.current !== next.id) return;
      drainingRef.current = null;
      if (aliveRef.current && activeChatKeyRef.current === key) pauseFollowUps(key, "failed");
    });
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
    if (chatWt?.removed) return setNote(FOLDER_GONE);
    if (currentChatKey && movingRef.current.has(currentChatKey))
      return setNote("This chat is moving to another branch. Send it in a moment.");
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
          setSentSwitch(target);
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
      ? FOLDER_GONE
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
    if (chatWt?.removed) throw FOLDER_GONE;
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

  // T-211: extension suggestions for this chat, or for a brand-new chat via its live run id.
  const suggestionTool = chat
    ? chatToolToExtensionTool(chat.tool)
    : pendingKey || queuedHere
      ? chatToolToExtensionTool(newChat.picks.tool)
      : null;
  const chatSuggestions = useChatSuggestions(suggestionTool, chat?.id ?? null, live.run?.id ?? null);

  /** Sends a follow-up after an extension is added to this chat's tool (T-211). Always queues
   * while a reply runs (never steers), because the new server only loads with the next reply. */
  const handleExtensionAdded = (text: string, added: AddedServer[]) => {
    if (!chat || !currentChatKey || !canAnswer) return;
    // Not signed in yet: the agent would only meet an error. The card sends this once it is.
    const here = added.find((a) => a.tool === chat.tool);
    if (!here || here.signIn === "needed" || here.signIn === "inTool") return;
    if (running || retryBlocked !== null) {
      queueFollowUp(currentChatKey, text);
      return;
    }
    // A new reply would end the background work, and steering into it wouldn't load the server.
    if (workers > 0) {
      setNote("Added. This chat can use it from your next message, once the background work has finished.");
      return;
    }
    void sendTextChecked(text, activePcLocal, false, (t) => void sendMessage(chat, t, mode), activePcLocal !== null);
  };
  const extensionAddedRef = useRef(handleExtensionAdded);
  extensionAddedRef.current = handleExtensionAdded;
  const stableExtensionAdded = useCallback(
    (text: string, added: AddedServer[]) => extensionAddedRef.current(text, added),
    [],
  );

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
    // T-228: a new chat works in the project folder, unless the owner picked another branch for it
    // or asked for a new one. Its model can still take a branch of its own later.
    let folder = picks.folder;
    const { own, branch: picked } = branchChoice;
    if (picks.folder && engine !== "plain" && (own || picked)) {
      wtBusyRef.current = true;
      setWtBusy(true);
      try {
        const project = picks.folder;
        const list = await api.listBranches(project);
        if (newFolderRef.current !== project) return;
        const branch = picked ?? list.current ?? list.base;
        const ready = wtReadyRef.current;
        if (!list.isRepo || !list.hasCommits || !branch) {
          // No git, or nothing to branch from yet: the folder itself.
        } else if (ready?.repo === project && ready.base === branch && ready.own === own) {
          // Made on an earlier Enter whose send didn't go through.
          folder = ready.path;
        } else if (own) {
          setNote("Making this chat's own branch…");
          const made = await api.createChatWorktree(project, branch, draft);
          void refreshWorktrees();
          if (newFolderRef.current !== project) return;
          folder = made.worktree.path;
          wtReadyRef.current = { repo: project, base: branch, own, path: folder };
          const note = folderNote(made);
          setNote(null);
          // A toast, not the note: the view moves to the new chat, which starts with no note.
          toast.show({
            tone: note.failed ? "danger" : "success",
            message: `This chat works on its own branch, ${made.worktree.branch}.${note.text}`,
          });
        } else if (branch !== list.current) {
          setNote(`Opening ${branch}…`);
          const to = await api.openChatBranch(project, branch);
          void refreshWorktrees();
          if (newFolderRef.current !== project) return;
          folder = to.folder;
          wtReadyRef.current = { repo: project, base: branch, own, path: folder };
          setNote(null);
          const note = folderNote(to.created);
          if (note.text) toast.show({ tone: note.failed ? "danger" : "success", message: note.text.trim() });
        }
      } catch (e) {
        setNote(
          `Couldn't set up the branch: ${typeof e === "string" ? e : e instanceof Error ? e.message : "unknown error"}`,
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
        // The chat really starts now: only from here may the picked branch reset (T-101).
        wtReadyRef.current = null;
        setBranchChoice(NO_CHOICE);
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
            : activeTool === "grok"
              ? (newChat.catalog?.grok[0]?.id ?? "")
              : "";
    const model = activeModel || fallbackModel;
    if (!model) return false;
    const agyFam = activeTool === "antigravity" && !src ? matchModel(newChat.catalog?.antigravity ?? [], model) : null;
    const effort: Effort | null = agyFam ? fitEffort(agyFam, activeEffort ?? "medium") : activeEffort;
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
  const readOnlyReason = chatWt?.removed ? FOLDER_GONE : null;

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
              ? FOLDER_GONE
              : !contextInfo?.canCompact
                ? "This chat can't be compacted from here."
                : null,
          run: () => void handleCompactContext(false, true),
        },
        handoff: {
          blocked: running
            ? "Wait for the reply to finish, then try again."
            : chatWt?.removed
              ? FOLDER_GONE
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

  const currentTarget = sentSwitch ?? (chat ? { tool: chat.tool, model: activeModel, source: activeSource } : null);
  const pendingSource =
    (pendingSwitch?.source && newChat.catalog?.local.find((s) => s.id === pendingSwitch.source)) || null;
  const pendingEngine =
    pendingSource && pendingSwitch
      ? pendingSwitch.engine && pendingSource.engines.includes(pendingSwitch.engine)
        ? pendingSwitch.engine
        : (pendingSource.engines[0] ?? "plain")
      : null;

  const pickOpenModel = (tool: ChatTool, f: ModelFamily) => {
    // The model the chat already runs on: nothing to switch, so no new session (T-215). Another level
    // is picked under the list.
    if (
      currentTarget &&
      !currentTarget.source &&
      currentTarget.tool === tool &&
      matchModel(listedModels(tool) ?? [f], currentTarget.model)?.id === f.id
    ) {
      setPendingSwitch(null);
      return;
    }
    setPendingSwitch({
      tool,
      model: f.id,
      effort: fitEffort(f, pendingSwitch?.effort ?? activeEffort ?? "medium"),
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

  const blocks = groupReplies(
    transcript?.messages ?? [],
    live.items,
    live.run !== null,
    shown.key === loadKey ? shown.firstKey : 0,
  );
  const lastLive = live.items[live.items.length - 1];
  // Task list (T-048): this session's live list; on open, the transcript's only while unfinished
  // (an old, finished plan stays hidden); none once a new message was sent until the run reports one.
  const transcriptTasks = transcript?.tasks?.some((t) => t.status !== "completed") ? transcript.tasks : undefined;
  const taskSource = live.tasks === undefined ? transcriptTasks : live.tasks;
  const shownTasks = taskSource && taskSource.length > 0 ? taskSource : null;
  // A finished list leaves its pinned spot for the reply that did the work (T-149).
  const tasksFinished = !!chat && !running && !!shownTasks && shownTasks.every((t) => t.status === "completed");
  /** The task list shows above the message box until it is finished, then in its reply. */
  const tasksPinned = !!shownTasks && !tasksFinished;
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
        : chat?.tool === "grok"
          ? "Grok"
          : null);
  const fallback = calloutVisible ? pickBestFallback(quotas, newChat.catalog, fallbackPoolToExclude) : null;

  const handoffStatusText = !handoffInfo
    ? "Reading handoff…"
    : handoffInfo.handoffFile
      ? `Using ${handoffInfo.handoffFile}${handoffInfo.updatedMs ? `, updated ${formatAgeAgo(handoffInfo.updatedMs)}` : ""}`
      : handoffInfo.status === "updating"
        ? "Updating handoff…"
        : handoffInfo.status === "none"
          ? "No handoff yet"
          : handoffInfo.isSwitchBack
            ? `Resumes its own session${handoffInfo.updatedMs ? `, updated ${formatAgeAgo(handoffInfo.updatedMs)}` : ""}`
            : handoffInfo.updatedMs
              ? `Handoff ready, updated ${formatAgeAgo(handoffInfo.updatedMs)}`
              : "Handoff preview (verbatim)";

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
              label: handoffInfo ? `Handoff (${formatTokens(handoffInfo.tokensEst)} tokens)` : "Handoff",
            },
            {
              value: "full",
              label: handoffInfo
                ? `Full history (${formatTokens(handoffInfo.fullHistoryTokensEst)} tokens)`
                : "Full history",
            },
          ]}
        />
      </div>
      <div className="flex items-center gap-1 px-2 pt-0.5 pb-1 text-[11px] text-text-muted">
        <span className="min-w-0 truncate">{handoffStatusText}</span>
        {handoffInfo?.text && (
          <MenuViewHandoffButton
            onView={() => setViewHandoff({ text: handoffInfo.text, tokens: handoffInfo.tokensEst })}
          />
        )}
      </div>
    </div>
  );

  const modelControlProps = buildModelControlProps({
    chat,
    newChat,
    activeEffort,
    sentSwitch,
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
    <main data-area="chat" className="relative flex min-h-0 flex-col bg-bg" {...feedEvents}>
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
      <header className="@container flex h-14 shrink-0 items-center gap-3 border-b border-line px-4 sm:px-6">
        <div data-phone="title" className="flex min-w-0 flex-col">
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
            <span className="hidden h-7 items-center gap-2 rounded-md border border-line bg-surface-card pr-2.5 pl-1 text-[12px] text-text-secondary @2xl:inline-flex">
              <ProviderMark provider={chat.tool} size="sm" />
              {toolName}
            </span>
          )}
          {(chat || pendingKey) && <WorkViewSwitch />}
          {composer.draftNote}
          {jobFolder && (
            <Button size="sm" icon="jobs" aria-label="Start build job" onClick={() => setJobDialogOpen(true)}>
              <span className="hidden @2xl:inline">Start build job</span>
            </Button>
          )}
        </div>
      </header>

      {chat ? (
        <div
          className="hub-chat-text min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-4 pt-6 pb-6 sm:px-6"
          // Room for the changed-files bar, so it never covers the end of the transcript.
          style={trayRoom ? { paddingBottom: trayRoom + 24 } : undefined}
        >
          <FolderColumn
            columnRef={feedRef}
            folder={chat.folder ?? null}
            className="hub-chat-column mx-auto flex flex-col gap-4"
            ariaLive="polite"
          >
            {!transcript && !error && !waitingForNew && live.items.length === 0 && (
              <p className="text-text-muted">Loading this chat…</p>
            )}
            {transcript?.truncated && (
              <div className="flex items-center gap-2.5">
                <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
                <Button size="sm" icon="chev-u" busy={loadingOlder} onClick={loadOlder}>
                  {loadingOlder ? "Loading…" : "Load older messages"}
                </Button>
                <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
              </div>
            )}
            {/* Under "Load older messages", so a failed load shows where it was clicked (T-185). */}
            {error && (
              <p ref={showError} className="text-danger">
                {error}
              </p>
            )}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg border border-line bg-surface-card px-3.5 py-2.5 text-text-tertiary">
                Earlier messages of this chat stay in {toolName}; the hub can't read them.
                {transcript.canContinue && " New replies show here."}
              </p>
            )}
            <ChatTranscript
              blocks={blocks}
              chat={chat}
              doneTasks={tasksFinished ? { atMs: live.tasksAt ?? 0, tasks: shownTasks } : null}
              suggestions={chatSuggestions}
              onExtensionAdded={canAnswer ? stableExtensionAdded : undefined}
              toolName={toolName}
              steerAfterReply={steerAfterReply}
              chatId={chat.id}
              runStartedAt={live.run?.startedAt ?? null}
              onViewHandoff={setViewHandoff}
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
            <QuestionCards chatId={chat.id} />
            <ApprovalCards chatId={chat.id} onSwitchAuto={() => setMode("auto")} />
            {live.run && <WorkingIndicator startedAt={live.run.startedAt} runId={live.run.id} waiting={asked} />}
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
            {away && <JumpToLatest bottom={trayRoom} onClick={jumpToLatest} />}
            <div ref={end} />
          </FolderColumn>
        </div>
      ) : pendingKey || queuedHere ? (
        <div className="hub-chat-text min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-4 py-6 sm:px-6">
          <div className="hub-chat-column mx-auto flex flex-col gap-4" aria-live="polite">
            <TranscriptBlocks
              blocks={blocks}
              workFor={(() => {
                const placed = placeInReplies(blocks, chatSuggestions, (s) => s.createdAtMs);
                return (key) => (placed.get(key) ?? []).map((s) => <SuggestionCard key={s.id} suggestion={s} />);
              })()}
              toolName={providerName(newChat.picks.tool)}
              steerAfterReply={newChat.picks.tool === "grok"}
              chatId={null}
              runStartedAt={live.run?.startedAt ?? null}
              onViewHandoff={setViewHandoff}
            />
            <QuestionCards chatId={null} />
            <ApprovalCards chatId={null} onSwitchAuto={() => setMode("auto")} />
            {live.run && <WorkingIndicator startedAt={live.run.startedAt} runId={live.run.id} waiting={asked} />}
            <TimedOutLines
              chatId={null}
              retryBlocked="Retry once this chat has its first reply."
              onRetry={() => {}}
              onChangeTimeout={onChangeApprovalTimeout}
            />
            {queuedHere && queued && <QueuedMessage queued={queued} {...queuedActions} />}
            {away && <JumpToLatest bottom={trayRoom} onClick={jumpToLatest} />}
            <div ref={end} />
          </div>
        </div>
      ) : (
        // The gutter on both sides keeps Home as wide as the message box, scrolling or not.
        <div className="min-h-0 flex-1 [scrollbar-gutter:stable_both-edges] overflow-y-auto px-3.5 py-6">
          {blank ? (
            <div className="flex h-full flex-col items-center justify-center gap-1 text-center">
              <p className="text-title text-text">{blank === "new" ? "Start a new chat" : "Chat cleared"}</p>
              <p className="text-text-muted">
                {blank === "new"
                  ? "Pick a folder and a model below, then say what you need."
                  : "The agent has no memory of it. Start a new task below."}
              </p>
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

      {/* As wide as the chat's column, or as Home's (T-218). */}
      <div
        className={`mx-auto w-full px-4 pb-5 sm:px-6 ${chat || pendingKey || queuedHere || blank ? "hub-chat-box" : "max-w-[840px]"}`}
      >
        {tasksPinned && shownTasks && (
          <ChatTasks key={currentChatKey} tasks={shownTasks} running={running} chatKey={currentChatKey} />
        )}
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
                            setSentSwitch(fallback.target);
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
                            setSentSwitch(fallback.target);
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
                    Continue on {fallback.label}, {Math.round(fallback.remainingPct)}% left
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
          below={tasksPinned || (calloutVisible && !!chat) || !!note}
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
                  steerAfterReply={steerAfterReply}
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
                          label={chatWt ? "Project" : chat.tool === "hub" && !pendingSwitch ? "Filed under" : "Runs in"}
                        />
                      )}
                      {/* Only where the chat really runs in the folder: a Hub chat is just filed under it, and
                      switching its branch would change files the chat never touches. */}
                      {chat.folder && (pendingSwitch ? pendingEngine !== "plain" : chat.tool !== "hub") && (
                        <BranchPicker
                          key={currentChatKey}
                          folder={chat.folder}
                          chat={chat}
                          worktree={chatWt}
                          disabled={running || workers > 0}
                          refreshKey={live.doneCount}
                          onMoving={(moving) => {
                            const key = chatKey(chat);
                            if (moving) movingRef.current.add(key);
                            else movingRef.current.delete(key);
                          }}
                        />
                      )}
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
                      {/* Plain chat never touches the folder's files, so it has no branch. */}
                      {newChat.picks.folder && newChat.engine !== "plain" && (
                        <BranchPicker
                          folder={newChat.picks.folder}
                          disabled={running || wtBusy}
                          newChat={{
                            ...branchChoice,
                            onOwn: (own) => setBranchChoice((c) => ({ ...c, own })),
                            onBranch: (branch) => setBranchChoice((c) => ({ ...c, branch })),
                          }}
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
                          ? "Pick a branch for this chat to go on"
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
                    {steerAfterReply
                      ? "Enter to send (answered after this reply), Ctrl+Enter to queue"
                      : canSteer
                        ? "Enter to steer, Ctrl+Enter to queue"
                        : `${toolName} reads messages after this reply. Enter to queue.`}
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
                          tooltip={
                            steerAfterReply
                              ? "Send: answered after this reply (Enter)"
                              : canSteer
                                ? "Steer: the reply reads it at its next step (Enter)"
                                : "Queue (Enter)"
                          }
                          onClick={() => void send("steer")}
                        >
                          {steerAfterReply ? "Send" : canSteer ? "Steer" : "Queue"}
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
        description={chat ? `${providerName(chat.tool)}: ${chat.title}` : undefined}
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
                    // Same branch too (T-228): a new one would leave the open changes behind.
                    const folder = chatWt?.repo ?? chat.folder ?? newChat.picks.folder;
                    const stay = { own: false, branch: chatWt?.branch ?? null };
                    if (folder !== newChat.picks.folder) keepBranchRef.current = stay;
                    setBranchChoice(stay);
                    newChat.setPicks((p) => ({
                      ...p,
                      folder,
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
    // A reset further off than a day needs its date (Codex and Grok plans run for a month).
    if (ms - Date.now() > 86_400_000) {
      return `resets ${new Date(ms).toLocaleDateString([], { day: "numeric", month: "short" })} at ${time}`;
    }
    return `resets at ${time}`;
  }
  return raw;
}
