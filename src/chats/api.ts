// Contract between the sidebar's project tree / chat view and the Rust `chats` module (T-009).
// Mirrors src-tauri/src/chats/model.rs. The index carries titles, times and folders only;
// message text arrives only in a Transcript, loaded when the owner opens that chat.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ChatTool = "claudeCode" | "antigravity" | "codex" | "grok" | "hub";

export interface ChatSummary {
  tool: ChatTool;
  /** The tool's own id (Claude Code session id, Antigravity conversation id) */
  id: string;
  title: string;
  /** Folder the chat ran in; null for chats with no folder */
  folder: string | null;
  /** Last activity, Unix milliseconds */
  updatedMs: number;
  /** UI only (T-011): a chat the hub just started, not yet in the index */
  isNew?: boolean;
  /** UI only (T-046): model id, source and level (T-215) known before `loadTranscript` finishes on a newly
   * adopted chat */
  pendingModel?: string;
  pendingSource?: LocalSourceId | null;
  pendingEffort?: Effort | null;
  /** A Claude Code chat on a Local · API model (T-034): "qwen38-27b-64k via Ollama" */
  via?: string;
  /** The git branch its folder is on (T-228), copied from the index; none for a chat that runs in no repo. */
  branch?: string;
  /** Hub thread id when this chat is part of a multi-model thread (T-046). */
  thread?: string;
  /** Sidebar row of a switched thread: the tool it started in, when it differs from `tool`. */
  groupTool?: ChatTool;
}

export interface ToolGroup {
  tool: ChatTool;
  /** Newest first */
  chats: ChatSummary[];
}

export interface Folder {
  /** Stable key (lowercase path); used for the remembered open state */
  key: string;
  path: string;
  name: string;
  updatedMs: number;
  tools: ToolGroup[];
}

export interface ChatToolStatus {
  tool: ChatTool;
  installed: boolean;
  chats: number;
}

export interface ChatIndex {
  /** Newest activity first */
  folders: Folder[];
  /** Chats with no folder, newest first */
  loose: ChatSummary[];
  tools: ChatToolStatus[];
  warnings: string[];
  /** Claude Code session id or Hub chat id -> "model via source" (T-034, T-035); copied onto each chat's `via` */
  via: Record<string, string>;
  /** Number of archived chats across tools (T-050). */
  archivedCount?: number;
  /** `chatKey`s of the chats the owner renamed (T-186). */
  renamed: string[];
  /** The git branch each chat folder is on now, by `ChatSummary.folder` (T-228); copied onto each chat's `branch`. */
  branches?: Record<string, string>;
}

export interface ArchivedChats {
  chats: ChatSummary[];
  via: Record<string, string>;
  renamed: string[];
}

export interface ArchiveResult {
  archivedInSource: boolean;
  note?: string | null;
}

export interface DeletePreview {
  title: string;
  tool: ChatTool;
  canDelete: boolean;
  files: string[];
  archivedSegments: number;
  reason?: string | null;
}

/** Copies the index's `via` tags onto the chats they belong to, and files Claude Code chats that run
 * on a Local · API model under Hub in the sidebar: they are the hub's chats, whatever tools they use.
 * The chats keep tool "claudeCode", so opening, archiving and deleting still go to Claude Code's files. */
export function withVia(index: ChatIndex): ChatIndex {
  const tag = (c: ChatSummary): ChatSummary => {
    // A Hub chat is only filed under its folder, so it works on no branch (T-228).
    const branch = c.folder && c.tool !== "hub" ? index.branches?.[c.folder] : undefined;
    const via = c.tool === "claudeCode" || c.tool === "hub" ? index.via?.[c.id] : undefined;
    return branch || via ? { ...c, ...(branch && { branch }), ...(via && { via }) } : c;
  };
  const regroup = (groups: ToolGroup[]): ToolGroup[] => {
    const tagged = groups.map((g) => ({ ...g, chats: g.chats.map(tag) }));
    // Threaded chats already carry their starting sidebar group from fold_threads (T-059).
    const moved = tagged.flatMap((g) => (g.tool === "claudeCode" ? g.chats.filter((c) => c.via && !c.thread) : []));
    if (moved.length === 0) return tagged;
    const out = tagged
      .map((g) => (g.tool === "claudeCode" ? { ...g, chats: g.chats.filter((c) => !c.via || c.thread) } : g))
      .filter((g) => g.chats.length > 0 || g.tool === "hub");
    const hub = out.find((g) => g.tool === "hub");
    const byNewest = (a: ChatSummary, b: ChatSummary) => b.updatedMs - a.updatedMs;
    if (hub) hub.chats = [...hub.chats, ...moved].sort(byNewest);
    else out.push({ tool: "hub", chats: moved.sort(byNewest) });
    return out;
  };
  return {
    ...index,
    folders: index.folders.map((f) => ({ ...f, tools: regroup(f.tools) })),
    loose: index.loose.map(tag),
  };
}

export type Role = "user" | "assistant" | "tool" | "switch" | "thinking";

export interface Message {
  role: Role;
  /** For tool steps, the tool name only */
  text: string;
  /** Model label shown above an assistant reply when a thread switches models (T-046). */
  modelLabel?: string;
  /** Context handoff text attached to a `switch` marker (T-046). */
  handoffText?: string;
  /** Estimated token count of the attached handoff (T-046). */
  handoffTokens?: number;
  /** How long a `thinking` message took, when known (T-062). */
  thoughtSeconds?: number;
  /** For a tool step, what it worked on (a file, a command), when the transcript keeps it (T-116). */
  detail?: string;
  /** What a tool step is for in the agent's own words, when it said so (T-207). */
  summary?: string;
  /** A tool step the owner did not allow (T-140). */
  denied?: boolean;
  /** The error of a tool step whose command failed: its exit code, then the end of its output (T-207). */
  failed?: string;
  /** When a user message was sent (ms), when the history keeps it (T-149). */
  atMs?: number;
  /** On a user message, how long the reply to it took (T-217). */
  worked?: { seconds: number; peakMb?: number };
}

export interface Transcript {
  /** Claude Code's current task list from the session file (T-048); absent when there is none */
  tasks?: PlanTask[];
  tool: ChatTool;
  id: string;
  title: string;
  folder: string | null;
  /** False when the hub can't read this tool's history (Antigravity) */
  historyAvailable: boolean;
  messages: Message[];
  /** True when older messages were left out */
  truncated: boolean;
  /** How many older messages were left out (T-185); absent in the browser mock. */
  hidden?: number;
  /** False when the hub can't reply here (Codex; Antigravity chats started in the app) */
  canContinue: boolean;
  /** Active model id, display label, local source, engine, and thread id (T-046). */
  model?: string | null;
  modelLabel?: string | null;
  source?: LocalSourceId | null;
  engine?: Engine | null;
  effort?: Effort | null;
  thread?: string | null;
}

/** Identifies a chat across tools. */
export interface ChatRef {
  tool: ChatTool;
  id: string;
}

export const chatKey = (c: ChatRef) => `${c.tool}:${c.id}`;

export const listChats = () => invoke<ChatIndex>("list_chats").then(withVia);
export const listArchivedChats = () =>
  invoke<ArchivedChats>("list_archived_chats").then((res) => ({
    ...res,
    chats: res.chats.map((c) =>
      (c.tool === "claudeCode" || c.tool === "hub") && res.via?.[c.id] ? { ...c, via: res.via[c.id] } : c,
    ),
  }));
/** One chat the Ctrl+K search found (T-089). Mirrors `ChatHit` in chats/search.rs. */
export interface ChatHit {
  chat: ChatSummary;
  /** Every word is in the title. */
  titleMatch: boolean;
  /** Text around the first message that holds every word; absent for a title-only hit. */
  snippet?: string;
}

export interface ChatSearch {
  /** Newest chat first, at most 30. */
  hits: ChatHit[];
  /** A cap stopped the scan early, so older chats may hold more matches. */
  partial: boolean;
}

/** Titles and message text across every chat; read-only. */
export const searchChats = (query: string) =>
  invoke<{ hits: (ChatHit & { via?: string })[]; partial: boolean }>("search_chats", { query }).then(
    (res): ChatSearch => ({
      partial: res.partial,
      hits: res.hits.map((hit) => (hit.via ? { ...hit, chat: { ...hit.chat, via: hit.via } } : hit)),
    }),
  );
export const archiveChat = (tool: ChatTool, id: string) => invoke<ArchiveResult>("archive_chat", { tool, id });
/** Longest name `rename_chat` keeps, as in `chats/names.rs`. */
export const NAME_CHARS = 120;
/** The owner's own name for a chat, kept by Central only; null goes back to the chat's title (T-186). */
export const renameChat = (tool: ChatTool, id: string, name: string | null) =>
  invoke<void>("rename_chat", { tool, id, name });
/** A chat's title as shown now, without a new scan; null when the chat is gone (T-186). */
export const chatTitle = (tool: ChatTool, id: string) => invoke<string | null>("chat_title", { tool, id });
export const unarchiveChat = (tool: ChatTool, id: string) => invoke<ArchiveResult>("unarchive_chat", { tool, id });
export const previewDeleteChat = (tool: ChatTool, id: string) =>
  invoke<DeletePreview>("preview_delete_chat", { tool, id });
export const deleteChat = (tool: ChatTool, id: string) => invoke<void>("delete_chat", { tool, id });
/** `from` is the first message to show, to keep or bring back older ones; without it, the newest (T-185). */
export const loadTranscript = (tool: ChatTool, id: string, from?: number) =>
  invoke<Transcript>("load_transcript", { tool, id, from });
/** Copies an Antigravity app chat for the CLI so the hub can continue it (T-024); returns the new transcript. */
export const copyAntigravityChat = (id: string) => invoke<Transcript>("copy_antigravity_chat", { id });

// Continuing a chat from the hub (T-010). Mirrors src-tauri/src/chats/runs.rs and the
// ProviderEvent contract in src-tauri/src/providers/mod.rs.

/** What the agent may do without asking; default "auto" (owner, 2026-12-28). "ask" is
 * shown as "Ask every time" (T-065): Claude Code asks the owner through the approval dialog. */
export type PermissionMode = "auto" | "ask" | "acceptEdits" | "plan" | "fullAccess";

export interface Usage {
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
}

/** One step of Claude Code's task list (T-048). */
export interface PlanTask {
  id: string;
  subject: string;
  status: "pending" | "in_progress" | "completed";
}

/** A shell command or subagent a Claude Code chat left running after its reply (T-055). */
export interface BackgroundTask {
  /** The CLI's id for the task; what Stop takes. */
  id: string;
  /** "local_bash" (a command) or "local_agent" (a subagent); other kinds are shown plainly. */
  kind: string;
  description: string;
  status: string;
  /** Start time, milliseconds since the Unix epoch. */
  startedMs: number;
  outputFile: string | null;
}

/** One subagent the main agent spawned (T-087): Claude Code's Agent tool, Antigravity's invoke_subagent or Codex's spawn (T-129). */
export interface Subagent {
  /** Stable for the subagent's life; events for the same id update one row. */
  id: string;
  /** Its type (Claude Code) or model (Antigravity); may be empty. */
  agentType: string;
  description: string;
  /** "stopped" is only for hub subagents (T-130): ended by the owner, the main agent or the token budget. */
  status: "spawning" | "running" | "done" | "failed" | "stopped";
  /** When the hub first saw it, ms since the Unix epoch; 0 on an update that doesn't know. */
  startedMs: number;
  /** Its latest tool step; empty until it reports one. */
  activity: string;
  /** Left running after the main reply. */
  background: boolean;
  /** Set on a subagent started through the hub's agents tools (T-130); absent on older events. */
  hub?: HubSubagentInfo | null;
}

/** Who a hub subagent is and what it was asked (T-130). Mirrors `HubSubagentInfo` in src-tauri. */
export interface HubSubagentInfo {
  /** The team member it runs as (T-144); empty in logs saved before. */
  member?: string;
  modelKey: string;
  /** The model's name as shown, such as "Gemini 4 Carbon". */
  model: string;
  provider: SubagentProvider;
  role: SubagentRole;
  access: "read" | "write";
  place: "chat" | "worktree";
  /** New input plus output. */
  tokens: number;
  inputTokens?: number;
  outputTokens?: number;
  cachedTokens?: number;
  steps?: number;
  /** The prompt the main agent sent it. */
  brief: string;
  /** A worktree writer's branch (`hub/...`). */
  branch?: string | null;
  /** "ready": a finished worktree writer the owner can merge into the chat's folder. */
  merge?: "none" | "ready" | "merging" | "merged";
  /** What the last merge said, e.g. "Merged automatically." or why it couldn't be. */
  mergeNote?: string | null;
  /** The note says a merge didn't apply. */
  mergeFailed?: boolean;
  /** The rules it was given when it started (T-133). */
  rules?: RuleSource[];
}

/** One rule file or text an agent follows (T-133). Mirrors `RuleSource` in src-tauri/src/rules. */
export interface RuleSource {
  scope: "global" | "project";
  /** The file as shown, or "Extra rules". */
  label: string;
  /** Full path; null for the extra rules. */
  path: string | null;
  tokens: number;
  /** "native": the tool loads it itself. "same": a file with the same text was sent. "near": left out, as `like` is nearly the same. */
  state: "sent" | "native" | "same" | "near" | "missing" | "unreadable";
  /** For "near": the label of the file the agent has instead. */
  like?: string;
}

export type SubagentRole = "reviewer" | "qa" | "coder" | "writer";
export type SubagentProvider =
  "claude" | "antigravity" | "codex" | "grok" | "ollama" | "strata" | "freellm" | "anthropic" | "openai" | "xai";

/** One MCP server (connector) of a Claude Code session (T-074). */
export interface McpServerStatus {
  name: string;
  /** The CLI's own word: "connected", "failed", "needs-auth", "pending" or "disabled". */
  status: string;
}

/** One part of the context window and its size in tokens (T-074). */
export interface ContextCategory {
  name: string;
  tokens: number;
}

export type ProviderEvent =
  | { kind: "started"; model: string; session_id: string }
  | { kind: "text_delta"; text: string }
  | { kind: "thinking_delta"; text: string }
  // The model began a thinking block, before any of its text (T-116).
  | { kind: "thinking_started" }
  | { kind: "tool_use"; tool: string; detail: string; summary?: string }
  // A command that failed; marks the step with the same tool and detail (T-207).
  | { kind: "tool_failed"; tool: string; detail: string; error: string }
  | { kind: "refused"; tool: string; detail: string }
  | ({ kind: "usage" } & Usage)
  | { kind: "billing"; api_key: boolean }
  | { kind: "cost"; total_usd: number; session_total: boolean }
  | { kind: "notice"; text: string }
  | { kind: "tasks"; tasks: PlanTask[] }
  // The live background tasks, the whole list each time; may arrive after "done" (T-055).
  | { kind: "background_tasks"; tasks: BackgroundTask[] }
  // A subagent spawned, progressed or ended; upserted by id; may arrive after "done" (T-087).
  | ({ kind: "subagent" } & Subagent)
  // The session's connectors and their state: at the start of a run, and again after a reconnect (T-074).
  | { kind: "mcp_servers"; servers: McpServerStatus[] }
  // What fills the context window; arrives after "done" (T-074).
  | { kind: "context_usage"; categories: ContextCategory[] }
  // Emitted once when a chat run launches (T-187), so every connected view (desktop and phone)
  // attaches the run to its chat, shows the user's message, and streams live.
  | {
      kind: "run_started";
      tool: ChatTool;
      chat_id: string;
      prompt: string;
      mode: PermissionMode;
      started_at_ms: number;
      from_tool?: ChatTool;
      from_chat_id?: string;
    }
  // Emitted when a steer message enters a running reply (T-187), so other connected views show it.
  | { kind: "steered"; id: string; text: string; at_ms: number }
  // A message sent while the reply ran reached the model; `id` is what steerChatRun returned.
  // May arrive after "done", when the message starts the CLI's next turn (T-110).
  | { kind: "steer_read"; id: string }
  | { kind: "done"; response: string }
  | { kind: "failed"; error: string }
  | { kind: "cancelled" };

/** Payload of the "chat-event" Tauri event. */
export interface ChatEvent {
  runId: string;
  /** Per-run sequence number for snapshot/stream deduplication; omitted for out-of-band events. */
  seq?: number;
  event: ProviderEvent;
}

/** Snapshot of one active chat run (or one still holding background tasks) from the core (T-187). */
export interface ActiveChatRun {
  runId: string;
  tool: ChatTool;
  chatId: string;
  fromTool?: ChatTool;
  fromChatId?: string;
  prompt: string;
  mode: PermissionMode;
  startedAtMs: number;
  active: boolean;
  seq: number;
  events: ProviderEvent[];
}

/** Lists every chat run currently streaming (or waiting on background tasks) so views catch up live. */
export const listActiveChatRuns = () => invoke<ActiveChatRun[]>("list_active_chat_runs");

/** Starts a reply in a chat; resolves with the run id once the CLI is running. */
export const sendChatMessage = (tool: ChatTool, id: string, prompt: string, mode: PermissionMode) =>
  invoke<string>("send_chat_message", { tool, id, prompt, mode });
/** Thinking level for a new chat (T-011). */
export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

/** A model family the new-chat picker offers; `efforts` empty when it has no levels. */
export interface ModelFamily {
  id: string;
  label: string;
  efforts: Effort[];
}

export interface ModelCatalog {
  claude: ModelFamily[];
  claudeInstalled: boolean;
  antigravity: ModelFamily[];
  /** Why the Antigravity list is empty */
  antigravityError: string | null;
  /** Codex's models, from `codex debug models` (T-108); empty when it isn't installed */
  codex: ModelFamily[];
  /** Why the Codex list is empty */
  codexError: string | null;
  /** Grok Build's models (`grok models`), T-230 */
  grok: ModelFamily[];
  /** Why the Grok list is empty */
  grokError: string | null;
  /** Local · API sources (T-033): Ollama, Strata, Central API (id freellm), Anthropic API, OpenAI API, Grok API (id xai) */
  local: LocalSource[];
}

/** How a chat on a Local · API model runs: Claude Code on the model (T-034), or text only (T-035). */
export type Engine = "claudeCode" | "plain";

export type LocalSourceId = "ollama" | "strata" | "freellm" | "anthropic" | "openai" | "xai";

/** One source in the picker's Local · API group. Mirrors `LocalSource` in chats/runs.rs. */
export interface LocalSource {
  id: LocalSourceId;
  label: string;
  /** How it's paid for: "local", "free" or "per token" */
  hint: string;
  models: ModelFamily[];
  /** Why `models` is empty: not running, or no key saved */
  note: string | null;
  engines: Engine[];
  /** Why "Claude Code tools" isn't offered (OpenAI's API) */
  toolsNote: string | null;
  /** A short fact per model id, such as Ollama's download size "6 GB" (T-089). */
  modelDetails?: Record<string, string>;
}

/** Starts a new chat in a tool's CLI (T-011); the chat id arrives in the "started" event. */
export const startChat = (
  tool: ChatTool,
  model: string,
  effort: Effort | null,
  folder: string | null,
  prompt: string,
  mode: PermissionMode,
  /** A Local · API source and engine (T-034); null for Claude Code and Antigravity models */
  source: LocalSourceId | null = null,
  engine: Engine | null = null,
  /** The team picked for it (T-144): a roster id or "none"; null follows the default team. */
  team: string | null = null,
) => invoke<string>("start_chat", { tool, model, effort, folder, prompt, mode, source, engine, team });
export const listModels = () => invoke<ModelCatalog>("list_models");
/** The model menu's options that reach a run (T-089): Claude Code's Fast mode, and for Ollama the
 * context window in tokens and how long an idle model stays in memory ("5m", "30m", "1h" or "-1"). */
export const setModelOptions = (fast: boolean, numCtx: number | null, keepAlive: string | null) =>
  invoke<void>("set_model_options", { fast, numCtx, keepAlive });
/** After a reply on an Ollama model: sets how long it stays loaded. False when a run still uses it. */
export const ollamaApplyKeepAlive = (model: string, keepAlive: string) =>
  invoke<boolean>("ollama_apply_keep_alive", { model, keepAlive });
/** What `get_subagent_log` returns (T-130): the subagent's row and every event it produced so far. */
export interface SubagentLog {
  subagent: Subagent;
  events: ProviderEvent[];
  /** The event counter at the moment of the snapshot; `events` may be coalesced, so never compare lengths. */
  seq: number;
}

/** Payload of the "subagent-event" Tauri event (T-130): an event inside one hub subagent. */
export interface SubagentEvent {
  subagentId: string;
  /** Per-subagent counter: 1 for its first event, +1 for each after. */
  seq: number;
  event: ProviderEvent;
}

export const getSubagentLog = (subagentId: string) => invoke<SubagentLog>("get_subagent_log", { subagentId });
/** Every hub subagent a chat started, oldest first, from their saved logs (T-142). */
export const listChatSubagents = (tool: ChatTool, id: string) =>
  invoke<Subagent[]>("list_chat_subagents", { tool, id });
/** Work a member left when the team's budget ran out. Mirrors `Pending` in subagents/team.rs. */
export interface PendingHandoff {
  id: string;
  member: string;
  memberId: string;
  handoff: string;
  /** False for one that was still waiting for its turn. */
  started: boolean;
}

/** A conversation's team (T-144). Mirrors `ChatTeamStatus` in src-tauri/src/subagents. */
export interface ChatTeamStatus {
  /** A roster id, "none", or null when the chat follows the default team. */
  team: string | null;
  usedTokens: number;
  limitTokens: number;
  pending: PendingHandoff[];
}

/** More tokens and go on, the chat's model finishes, go on after a reset, or nothing. */
export type TeamBudgetChoice = "add" | "lead" | "fresh" | "dismiss";

export const getChatTeam = (tool: ChatTool, id: string) => invoke<ChatTeamStatus>("get_chat_team", { tool, id });
/** Settles the waiting handoffs; resolves to the message to send (empty for "dismiss"). */
export const chooseTeamBudget = (tool: ChatTool, id: string, choice: TeamBudgetChoice) =>
  invoke<string>("choose_team_budget", { tool, id, choice });
export const cancelSubagent = (subagentId: string) => invoke<boolean>("cancel_subagent", { subagentId });
/** Applies a finished worktree writer's changes to its chat's folder (T-130); resolves to a message. */
export const mergeSubagent = (subagentId: string) => invoke<string>("merge_subagent", { subagentId });
export const onSubagentEvent = (handler: (e: SubagentEvent) => void) =>
  listen<SubagentEvent>("subagent-event", (e) => handler(e.payload));

/** Fires after the core rescanned chats because the hub created one. */
export const onChatsChanged = (handler: () => void) => listen("chats-changed", () => handler());
/** The system folder picker; null when the owner cancels. */
export const pickFolder = async () => {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, title: "Folder for this chat" });
  return typeof r === "string" ? r : null;
};

/** Stops a run and everything it started. False when the hub no longer held it, so no `cancelled` event will come (T-126). */
export const cancelChatRun = (runId: string) => invoke<boolean>("cancel_chat_run", { runId });

/** The backend's refusal text when a running reply can't take a message; the composer then queues it (T-110). */
export const NOT_STEERABLE = "This reply can't take a message while it runs.";

/** Sends a message into a running reply (T-110). Resolves to the message's id, which a later
 * "steer_read" event carries once the model reads it; rejects with NOT_STEERABLE when the
 * run can't take one (not Claude Code, or its reply just ended), so the caller queues it. */
export const steerChatRun = (runId: string, text: string) => invoke<string>("steer_chat_run", { runId, text });

/** Where a chat runs (T-083). Mirrors src-tauri/src/chats/workspace_info.rs. */
export interface ChatEnvironment {
  /** The chat's folder; null for a chat with none. */
  folder: string | null;
  /** False when the folder is gone from disk. */
  folderExists: boolean;
  isRepo: boolean;
  /** The checked-out branch, or "detached <short id>". */
  branch: string | null;
  instructions: { name: string; found: boolean }[];
}

export interface ChangedFile {
  path: string;
  /** "M" changed, "A" added, "D" deleted, "R" renamed, "?" new and not tracked yet. */
  status: string;
  /** Lines added and removed against the last commit; a new text file counts all its lines as added; null for binary or very large files. */
  added: number | null;
  removed: number | null;
  /** When the file was last written (ms since the Unix epoch); null for a deleted file. */
  modifiedMs: number | null;
}

/** What changed in the chat's folder since the chat was opened in this app session, newest first (T-083). */
export interface ChatChanges {
  isRepo: boolean;
  files: ChangedFile[];
  added: number;
  removed: number;
  /** Changed files beyond the listed ones. */
  more: number;
  /** Files that were already uncommitted when the chat was opened, and are not listed. */
  already: number;
  /** When the chat was opened here (ms since the Unix epoch). */
  sinceMs: number;
}

/** A local branch of a chat's folder (T-096). Mirrors src-tauri/src/chats/branches.rs. */
export interface BranchInfo {
  name: string;
  current: boolean;
  /** How it relates to the default branch. */
  relation: "base" | "ahead" | "merged" | "same" | "unknown";
  /** Commits ahead of the default branch (for "ahead"). */
  ahead: number;
  /** The other folder it is checked out in, when a chat can't join it there (a job's); it can't be picked. */
  lockedBy: string | null;
  /** The project folder is on it, seen from a chat that works elsewhere (T-228). */
  inProject: boolean;
  /** It is checked out in a chat's own folder, whether or not a chat is there now. */
  inWorktree: boolean;
  /** Titles of chats working on it in their own folder (T-228): picking it shares that folder. */
  usedBy: string[];
}

export interface BranchList {
  /** False for a folder that is gone or isn't a git work tree: the branch button stays hidden. */
  isRepo: boolean;
  /** The checked-out branch; null when HEAD is detached. */
  current: string | null;
  /** The default branch the notes compare against. */
  base: string | null;
  branches: BranchInfo[];
  /** False before the first commit: there is nothing to start a branch from. */
  hasCommits: boolean;
  /** Uncommitted files, untracked ones included. */
  dirtyCount: number;
  /** The first few, as "M path" lines. */
  dirtyFiles: string[];
}

export interface SwitchResult {
  list: BranchList;
  /** True when the uncommitted changes were stashed first (they stay in `git stash`). */
  stashed: boolean;
}

export const listBranches = (folder: string) => invoke<BranchList>("list_branches", { folder });
/** Switches the project folder itself, and so every chat in it, to a local branch; `stash` stashes
 * uncommitted changes first. Never forces. For one chat use `moveChatToBranch`. */
export const switchBranch = (folder: string, branch: string, stash: boolean) =>
  invoke<SwitchResult>("switch_branch", { folder, branch, stash });

/** Where a chat on a branch works (T-228). Mirrors `BranchFolder` in chats/worktrees.rs. */
export interface BranchFolder {
  folder: string;
  branch: string;
  /** Set when a worktree was made for it just now. */
  created: CreateWorktreeResult | null;
  /** Uncommitted files that came along. */
  brought: number;
}

/** Moves one chat to an existing branch: to the folder it is checked out in, or a new one (T-228). */
export const moveChatToBranch = (tool: ChatTool, id: string, branch: string) =>
  invoke<BranchFolder>("move_chat_to_branch", { tool, id, branch });
/** Gives one chat a new branch in its own folder; `bring` moves its folder's uncommitted changes there. */
export const createChatBranch = (tool: ChatTool, id: string, name: string, bring: boolean) =>
  invoke<BranchFolder>("create_chat_branch", { tool, id, name, bring });
/** The folder a new chat starts in to work on an existing branch. */
export const openChatBranch = (folder: string, branch: string) =>
  invoke<BranchFolder>("open_chat_branch", { folder, branch });
/** A chat changed folder, by the owner or by its own agent during a reply. */
export const onChatMoved = (handler: (moved: { tool: ChatTool; id: string; folder: string }) => void) =>
  listen<{ tool: ChatTool; id: string; folder: string }>("chat-moved", (e) => handler(e.payload));

/** A chat worktree the hub made (T-101). Mirrors `ChatWorktree` in chats/worktrees.rs. */
export interface ChatWorktree {
  /** The worktree folder; the chat runs here. */
  path: string;
  /** The folder the owner picked; the sidebar files the chat under it. */
  repo: string;
  /** The branch its folder is on now. */
  branch: string;
  /** The branch it was made with, when it is on another one now. */
  madeBranch?: string;
  /** The local branch it started from; PRs go into it. */
  base: string;
  createdMs: number;
  pr: number | null;
  removed: boolean;
  branchDeleted: boolean;
  /** Why the branch was kept or deleted, or why the folder disappeared. */
  note: string | null;
}

export interface WorktreeSetupOutcome {
  command: string;
  ok: boolean;
  seconds: number;
  /** The end of the output of a failed run. */
  tail: string;
}

export interface CreateWorktreeResult {
  worktree: ChatWorktree;
  /** Ignored files copied because `.worktreeinclude` lists them. */
  copied: string[];
  skipped: number;
  hasIncludeFile: boolean;
  /** Non-null when listing or copying `.worktreeinclude` files hit an error or timeout. */
  copyWarning: string | null;
  setup: WorktreeSetupOutcome | null;
}

export interface WorktreeStatus {
  worktree: ChatWorktree;
  exists: boolean;
  /** False when the start branch was deleted or renamed since. */
  baseExists: boolean;
  /** Commits its start branch doesn't have (without it: commits no other branch has). */
  ahead: number;
  /** Commits not on GitHub yet. */
  unpushed: number;
  dirtyCount: number;
  /** Folder size in MB when measured or cached; null when not requested yet or unavailable. */
  sizeMb: number | null;
  sizePartial: boolean;
}

export interface MergeTarget {
  branch: string;
  /** Where it's checked out; null means a temporary worktree is used. */
  folder: string | null;
  blocked: string | null;
}

export interface BranchFate {
  delete: boolean;
  reason: string;
}

export interface WorktreeSettings {
  setupCommand: string;
  /** Lines of the repo's `.worktreeinclude`; null when it has none. */
  include: string[] | null;
  location: string;
}

export const listChatWorktrees = () => invoke<ChatWorktree[]>("list_chat_worktrees");
/** Makes a worktree on a new `hub/` branch from `base` for a new chat; copies `.worktreeinclude`
 * files and runs the repo's setup command. */
export const createChatWorktree = (folder: string, base: string, title: string) =>
  invoke<CreateWorktreeResult>("create_chat_worktree", { folder, base, title });
export const chatWorktreeStatus = (path: string, includeSize = true) =>
  invoke<WorktreeStatus>("chat_worktree_status", { path, includeSize });
/** Pushes the worktree's branch and opens a PR into its start branch (or pushes to the PR it has). */
/** `created` is false for a push to the PR it had, or a PR already open on GitHub that was linked. */
export const chatWorktreeCreatePr = (path: string) =>
  invoke<{ number: number; created: boolean }>("chat_worktree_create_pr", { path });
export const chatWorktreeMergeTargets = (path: string) =>
  invoke<MergeTarget[]>("chat_worktree_merge_targets", { path });
export const chatWorktreeMerge = (path: string, target: string) =>
  invoke<string>("chat_worktree_merge", { path, target });
/** What removing would do to the branch. */
export const chatWorktreeBranchFate = (path: string) => invoke<BranchFate>("chat_worktree_branch_fate", { path });
/** Removes the worktree folder (never forced); deletes the branch only when it's fully merged. */
export const removeChatWorktree = (path: string) => invoke<BranchFate>("remove_chat_worktree", { path });
export const chatWorktreeSettings = (folder: string) => invoke<WorktreeSettings>("chat_worktree_settings", { folder });
export const setChatWorktreeSetup = (folder: string, command: string) =>
  invoke<void>("set_chat_worktree_setup", { folder, command });

export const getChatEnvironment = (tool: ChatTool, id: string) =>
  invoke<ChatEnvironment>("get_chat_environment", { tool, id });
/** The rules the chat's next reply gets (T-133). */
export const getChatRules = (tool: ChatTool, id: string) => invoke<RuleSource[]>("get_chat_rules", { tool, id });
export const getChatChanges = (tool: ChatTool, id: string) => invoke<ChatChanges>("get_chat_changes", { tool, id });
/** Reconnects one MCP server of a live run (T-074); the new state arrives as an "mcp_servers"
 * event. Fails once the run's process has ended. */
export const reconnectMcpServer = (runId: string, server: string) =>
  invoke<void>("reconnect_mcp_server", { runId, server });

/** Stops one background task of a run (T-055); the list updates when the CLI confirms. */
export const stopBackgroundTask = (runId: string, taskId: string) =>
  invoke<void>("stop_background_task", { runId, taskId });
/** What a background command has printed so far (the end of its output file), or a subagent's transcript. */
export interface TaskOutput {
  /** False until the CLI has created the file (a task that has printed nothing yet). */
  found: boolean;
  text: string;
  /** True when the start was cut off to keep the answer small. */
  truncated: boolean;
}
/**
 * The end of a background command's output, or a subagent's transcript as plain text (`agent`),
 * read only (T-075).
 */
export const readBackgroundOutput = (chatId: string, taskId: string, agent: boolean) =>
  invoke<TaskOutput>("read_background_output", { chatId, taskId, agent });
/** Subscribes to every run's events; resolves with the unsubscribe function. */
export const onChatEvent = (handler: (e: ChatEvent) => void) =>
  listen<ChatEvent>("chat-event", (e) => handler(e.payload));

/** How an open chat is carried across a model switch (T-046). */
export type SwitchCarry = "handoff" | "full";

export interface SwitchTarget {
  tool: ChatTool;
  model: string;
  effort: Effort | null;
  source: LocalSourceId | null;
  engine: Engine | null;
}

export interface HandoffInfo {
  status: "ready" | "updating" | "none";
  text: string;
  tokensEst: number;
  fullHistoryTokensEst: number;
  updatedMs: number | null;
  writer: string | null;
  isSwitchBack: boolean;
  handoffFile?: string | null;
}

export interface ChatContextInfo {
  usedTokens: number;
  /** The model's window; 0 when not known yet (Claude Code reports it after a reply). */
  windowTokens: number;
  exact: boolean;
  messagesTokens: number;
  cachedTokens: number;
  systemTokens: number;
  handoffTokens: number;
  handoffFile: string | null;
  canCompact: boolean;
  canReset: boolean;
  modelLabel: string;
  handoffText: string;
  /** The parts of the window as Claude Code last reported them (T-074); absent for other
   * providers and until a reply has run in this app session. */
  categories?: ContextCategory[];
}

export interface SwitchChatResult {
  runId: string;
  threadId: string;
  activeTool: ChatTool;
  activeId: string | null;
  activeVia: string | null;
}

export const getChatHandoff = (tool: ChatTool, id: string, target?: SwitchTarget | null) =>
  invoke<HandoffInfo>("get_chat_handoff", { tool, id, target: target ?? null });

/** Tokens and API cost of a group of chats. Mirrors `SpendTotals` in src-tauri/src/usage/model.rs. */
export interface SpendTotals {
  /** New input; what came from the cache is apart. */
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  /** US dollars through API keys; 0 on a plan or a local model. */
  costUsd: number;
}

/** What a whole conversation used, with the subagents it started through Central (T-135). */
export interface ChatSpend {
  main: SpendTotals;
  subagents: SpendTotals;
  subagentCount: number;
}

export const getChatSpend = (tool: ChatTool, id: string) => invoke<ChatSpend>("get_chat_spend", { tool, id });

export const getChatContext = (tool: ChatTool, id: string) => invoke<ChatContextInfo>("get_chat_context", { tool, id });

/** A chat's running totals for the context panel (T-072, src-tauri/src/chats/stats.rs). */
export interface ChatStats {
  /** The latest turns, oldest first: tokens (input, cache writes and output) and busy time. */
  turns: { tokens: number; startedMs: number; busyMs: number }[];
  turnCount: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  /** Set when any part of the chat was billed per token. */
  costUsd: number | null;
  busyMs: number;
  models: {
    tool: ChatTool;
    source: string | null;
    model: string;
    turns: number;
    tokens: number;
    costUsd: number | null;
    billing: "plan" | "api" | "quota" | "local";
  }[];
  /** False when part of the chat ran on a tool that reports no usage, or its session file couldn't be read. */
  complete: boolean;
  /** The tools behind `complete: false`, by display name ("Antigravity", "Codex", "Claude", "Claude Code"). */
  unreported: string[];
}

export const getChatStats = (tool: ChatTool, id: string) => invoke<ChatStats>("get_chat_stats", { tool, id });

export const refreshChatHandoff = (tool: ChatTool, id: string) =>
  invoke<HandoffInfo>("refresh_chat_handoff", { tool, id });

export const switchChatModel = (
  tool: ChatTool,
  id: string,
  target: SwitchTarget,
  carry: SwitchCarry,
  prompt: string,
  mode: PermissionMode,
  resetContext = false,
) => invoke<SwitchChatResult>("switch_chat_model", { tool, id, target, carry, prompt, mode, resetContext });
