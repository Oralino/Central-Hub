// Stand-in for the chat commands so `npm run dev` in a plain browser shows the sidebar tree
// and a transcript. Chosen by client.ts only when __TAURI_INTERNALS__ is absent.
import type {
  ChatTeamStatus,
  PendingHandoff,
  TeamBudgetChoice,
  BranchFate,
  ChatWorktree,
  CreateWorktreeResult,
  MergeTarget,
  WorktreeSettings,
  WorktreeStatus,
  ArchiveResult,
  ArchivedChats,
  BranchFolder,
  BranchInfo,
  BranchList,
  ChatChanges,
  ChatHit,
  ChatSearch,
  ChatEnvironment,
  BackgroundTask,
  Subagent,
  SubagentEvent,
  SubagentLog,
  RuleSource,
  ChatSpend,
  HubSubagentInfo,
  McpServerStatus,
  ChatEvent,
  ActiveChatRun,
  ChatIndex,
  ChatSummary,
  ChatTool,
  DeletePreview,
  Effort,
  HandoffInfo,
  LocalSourceId,
  Message,
  ModelCatalog,
  PermissionMode,
  ProviderEvent,
  SwitchCarry,
  SwitchChatResult,
  SwitchResult,
  SwitchTarget,
  Transcript,
} from "./api";
import { chatKey, withVia } from "./api";
import { FILES_DEMO_MESSAGES } from "../files/devMockReplies";
import { readingFolders, readingMessages } from "./devMockReading";

const pause = <T>(v: T, ms = 120) => new Promise<T>((r) => setTimeout(() => r(v), ms));
const now = Date.now();
const h = 3_600_000;

function chats(tool: ChatTool, folder: string | null, titles: string[], start: number): ChatSummary[] {
  return titles.map((title, i) => ({
    tool,
    id: `${tool}-${start + i}`,
    title,
    folder,
    updatedMs: now - (start + i) * h,
  }));
}

const hub = "C:\\Documents\\Script\\Central Hub";
const game = "C:\\Code\\pixel-garden";

const index: ChatIndex = {
  renamed: [],
  folders: [
    ...readingFolders,
    {
      key: hub.toLowerCase(),
      path: hub,
      name: "Central Hub",
      updatedMs: now,
      tools: [
        {
          tool: "claudeCode",
          chats: chats(
            "claudeCode",
            hub,
            [
              "Sidebar projects and chats",
              "Extensions follow-ups",
              "Trim WebView2 memory",
              "Add CI",
              "Scaffold the app",
              "Provider spikes",
            ],
            0,
          ),
        },
        { tool: "antigravity", chats: chats("antigravity", hub, ["Plan the job runner", "Antigravity CLI spike"], 2) },
        { tool: "grok", chats: chats("grok", hub, ["Add CSV export"], 3) },
        { tool: "hub", chats: chats("hub", hub, ["Explain the run map"], 40) },
      ],
    },
    {
      key: game.toLowerCase(),
      path: game,
      name: "pixel-garden",
      updatedMs: now - 30 * h,
      tools: [{ tool: "claudeCode", chats: chats("claudeCode", game, ["Tile renderer", "Save files"], 30) }],
    },
    ...Array.from({ length: 10 }, (_, i) => {
      const path = `C:\\Code\\sample-${i + 1}`;
      return {
        key: path.toLowerCase(),
        path,
        name: `sample-${i + 1}`,
        updatedMs: now - (50 + i) * h,
        tools: [{ tool: "claudeCode" as const, chats: chats("claudeCode", path, ["A chat"], 50 + i * 2) }],
      };
    }),
  ],
  loose: chats("antigravity", null, ["Quick question about Rust lifetimes"], 5),
  tools: [
    { tool: "claudeCode", installed: true, chats: 19 },
    { tool: "antigravity", installed: true, chats: 3 },
    { tool: "codex", installed: false, chats: 0 },
    { tool: "grok", installed: true, chats: 1 },
  ],
  warnings: [],
  via: { "claudeCode-0": "qwen38-27b-64k via Ollama", "hub-40": "qwen38-27b-64k via Ollama" },
};

const mockArchived = new Set<string>();
/** chatKey -> the owner's name (T-186). */
const mockNames = new Map<string, string>();
const named = (c: ChatSummary): ChatSummary => ({ ...c, title: mockNames.get(chatKey(c)) ?? c.title });
const mockDeleted = new Set<string>();
const mockListeners = new Set<() => void>();
const notifyMock = () => mockListeners.forEach((fn) => fn());

const allMockChats = (): ChatSummary[] => [
  ...index.folders.flatMap((f) => f.tools.flatMap((g) => g.chats)),
  ...index.loose,
];

export const listChats = () => {
  const active = (c: ChatSummary) => !mockArchived.has(chatKey(c)) && !mockDeleted.has(chatKey(c));
  const filtered: ChatIndex = {
    ...index,
    folders: index.folders
      .map((f) => ({
        ...f,
        tools: f.tools.map((g) => ({ ...g, chats: g.chats.filter(active) })).filter((g) => g.chats.length > 0),
      }))
      .filter((f) => f.tools.length > 0),
    loose: index.loose.filter(active),
    archivedCount: allMockChats().filter((c) => mockArchived.has(chatKey(c)) && !mockDeleted.has(chatKey(c))).length,
  };
  return pause(
    withVia({
      ...filtered,
      folders: filtered.folders.map((f) => ({
        ...f,
        tools: f.tools.map((g) => ({ ...g, chats: g.chats.map(named) })),
      })),
      loose: filtered.loose.map(named),
      renamed: [...mockNames.keys()],
    }),
  );
};

/** Browser stand-in for the Ctrl+K search (T-089): every word in the title or a message. */
export const searchChats = (query: string): Promise<ChatSearch> => {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (query.trim().length < 2) return pause({ hits: [], partial: false }, 60);
  const has = (text: string) => words.every((w) => text.toLowerCase().includes(w));
  const hits: ChatHit[] = [];
  for (const chat of allMockChats()) {
    if (mockArchived.has(chatKey(chat)) || mockDeleted.has(chatKey(chat))) continue;
    const titleMatch = has(chat.title);
    const message = getOrCreateState(chat.tool, chat.id, chat.title).messages.find(
      (m) => (m.role === "user" || m.role === "assistant") && has(m.text),
    );
    if (!titleMatch && !message) continue;
    let snippet: string | undefined;
    if (message) {
      const at = Math.max(0, message.text.toLowerCase().indexOf(words[0]));
      const from = Math.max(0, at - 40);
      snippet = `${from > 0 ? "…" : ""}${message.text.slice(from, at + 80).replace(/\s+/g, " ")}…`;
    }
    hits.push({ chat: { ...chat, via: index.via[chat.id] }, titleMatch, snippet });
  }
  hits.sort((a, b) => b.chat.updatedMs - a.chat.updatedMs);
  return pause({ hits: hits.slice(0, 30), partial: false }, 120);
};

export const listArchivedChats = (): Promise<ArchivedChats> => {
  const chats = allMockChats()
    .filter((c) => mockArchived.has(chatKey(c)) && !mockDeleted.has(chatKey(c)))
    .map((c) => (index.via[c.id] ? { ...c, via: index.via[c.id] } : c));
  return pause({ chats: chats.map(named), via: index.via, renamed: [...mockNames.keys()] });
};

export const chatTitle = (tool: ChatTool, id: string): Promise<string | null> => {
  const found = allMockChats().find((c) => c.tool === tool && c.id === id);
  return pause(found ? named(found).title : null);
};

export const renameChat = (tool: ChatTool, id: string, name: string | null): Promise<void> => {
  const key = chatKey({ tool, id });
  if (name === null) mockNames.delete(key);
  else mockNames.set(key, name);
  notifyMock();
  return pause(undefined);
};

export const archiveChat = (tool: ChatTool, id: string): Promise<ArchiveResult> => {
  mockArchived.add(chatKey({ tool, id }));
  notifyMock();
  return pause({ archivedInSource: tool === "antigravity" });
};

export const unarchiveChat = (tool: ChatTool, id: string): Promise<ArchiveResult> => {
  mockArchived.delete(chatKey({ tool, id }));
  notifyMock();
  return pause({ archivedInSource: tool === "antigravity" });
};

export const previewDeleteChat = (tool: ChatTool, id: string): Promise<DeletePreview> => {
  const found = allMockChats().find((c) => c.tool === tool && c.id === id);
  const canDelete =
    tool === "hub" || tool === "claudeCode" || tool === "antigravity" || tool === "codex" || tool === "grok";
  const mockFiles: Record<string, string> = {
    hub: `C:\\Users\\demo\\AppData\\Roaming\\Central Hub\\hub-chats\\${id}.json`,
    claudeCode: `C:\\Users\\demo\\.claude\\projects\\C--Documents-Script-Central-Hub\\${id}.jsonl`,
    antigravity: `C:\\Users\\demo\\.gemini\\antigravity-cli\\conversations\\${id}.db`,
    grok: `C:\\Users\\demo\\.grok\\sessions\\${id}`,
    codex: `C:\\Users\\demo\\.codex\\sessions\\2026\\12\\15\\rollout-2026-12-15T10-00-00-${id}.jsonl`,
  };
  return pause({
    title: found?.title ?? id,
    tool,
    canDelete,
    files: canDelete ? [mockFiles[tool]] : [],
    archivedSegments: 0,
    reason: canDelete ? null : "This kind of chat can only be archived from Central.",
  });
};

export const deleteChat = (tool: ChatTool, id: string): Promise<void> => {
  const k = chatKey({ tool, id });
  mockArchived.delete(k);
  mockDeleted.add(k);
  notifyMock();
  return pause(undefined);
};

interface MockChatState {
  messages: Message[];
  model: string;
  modelLabel: string;
  source: LocalSourceId | null;
  engine: "claudeCode" | "plain" | null;
  thread: string | null;
  visitedTargets: string[];
}

const mockChatStates = new Map<string, MockChatState>();

function defaultStateFor(tool: ChatTool, id: string, title: string): MockChatState {
  const reading = readingMessages(id);
  if (reading) {
    return {
      messages: reading,
      model: "sonnet",
      modelLabel: "Sonnet 5.5",
      source: null,
      engine: null,
      thread: null,
      visitedTargets: [],
    };
  }
  const via = index.via[id];
  if (via) {
    return {
      messages: [
        { role: "user", text: `Work on ${title}` },
        { role: "assistant", text: "Ready to continue with local tools.", modelLabel: via },
      ],
      model: "qwen38-27b-64k",
      modelLabel: via,
      source: "ollama",
      engine: tool === "hub" ? "plain" : "claudeCode",
      thread: null,
      visitedTargets: [],
    };
  }
  return {
    messages:
      tool === "claudeCode"
        ? [
            { role: "user", text: "Show the real chats in the sidebar." },
            {
              role: "assistant",
              text: "I'll read the session files' heads and tails only, so it stays fast.",
              modelLabel: "Opus 5.5",
            },
            { role: "tool", text: "Read" },
            {
              role: "assistant",
              modelLabel: "Opus 5.5",
              text: "**Cause:** the CLI writes `Five Hour` spelled out. It returns:\n\n```\nGemini Models   Five Hour Limit Remaining  100%\nClaude and GPT  Weekly Limit Remaining     50%\n```\n\n- Folders, then tools, then chats.\n- Reset times show in [local time](https://example.com).\n\n| Pool | 5-hour |\n|---|---|\n| Gemini | 100% |",
            },
            ...FILES_DEMO_MESSAGES,
          ]
        : [
            { role: "user", text: "Run final QA checks on the branch." },
            { role: "tool", text: "run_command" },
            {
              role: "assistant",
              modelLabel: tool === "antigravity" ? "Gemini 4 Neon" : "Hub",
              text: "No secrets or debug leftovers found.",
            },
          ],
    model: tool === "claudeCode" ? "opus" : tool === "antigravity" ? "gemini-4-neon" : "auto",
    modelLabel: tool === "claudeCode" ? "Opus 5.5" : tool === "antigravity" ? "Gemini 4 Neon" : "Hub",
    source: null,
    engine: null,
    thread: null,
    visitedTargets: [],
  };
}

function getOrCreateState(tool: ChatTool, id: string, title: string): MockChatState {
  const key = `${tool}:${id}`;
  let state = mockChatStates.get(key);
  if (!state) {
    state = defaultStateFor(tool, id, title);
    mockChatStates.set(key, state);
  }
  return state;
}

export const loadTranscript = (tool: ChatTool, id: string): Promise<Transcript> => {
  const all = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  const c = all.find((x) => x.tool === tool && x.id === id);
  if (!c) return Promise.reject("This chat is no longer in the list. Refresh and try again.");
  const state = getOrCreateState(tool, id, c.title);
  return pause({
    tool,
    id,
    title: c.title,
    folder: c.folder,
    historyAvailable: true,
    canContinue: tool !== "antigravity" || id.endsWith("3") || id.includes("-new-") || copied.has(id),
    truncated: false,
    messages: state.messages.map((m) => ({ ...m })),
    model: state.model,
    modelLabel: state.modelLabel,
    source: state.source,
    engine: state.engine,
    thread: state.thread,
  });
};

// T-024: the copy makes a mock app chat continuable.
const copied = new Set<string>();
export const copyAntigravityChat = async (id: string): Promise<Transcript> => {
  copied.add(id);
  const t = await loadTranscript("antigravity", id);
  return { ...t, canContinue: true };
};

// T-010: a scripted reply so the continued-chat view can be tried in a browser.
let nextRun = 0;
const handlers = new Set<(e: ChatEvent) => void>();
// T-062: the reply thinks first, so the live "Thinking…" row and the saved "Thought for" row show.
const THINKING =
  "The user wants the login error fixed. The stack trace points at useSession, which reads the token before the store has loaded. I should check where the store is created, then guard the read and add a test for the empty state.";

/** What the mock agent says between two steps, and the command that fails after it (T-207). */
const MOCK_UPDATE = "Found where the token is read. I'm running the tests before I change anything.";
const MOCK_FAILURE = "Exit code 1\n42 passed, 1 failed";

const timers = new Map<string, ReturnType<typeof setTimeout>[]>();
const emit = (runId: string, event: ProviderEvent) => handlers.forEach((h) => h({ runId, event }));
/** Mock replies still running, for the RAM mock's per-chat figures (T-063). */
export const devRunningReplies = new Map<string, { chatId: string; tool: ChatTool }>();

/** The background tasks a "background" prompt leaves running, by run id (T-055). */
const mockBackground = new Map<string, BackgroundTask[]>();
function backgroundScript(runId: string): ProviderEvent {
  const startedMs = Date.now();
  const tasks: BackgroundTask[] = [
    {
      id: "bg-1",
      kind: "local_bash",
      description: "Run sleep 120 in background",
      status: "running",
      startedMs,
      outputFile: null,
    },
    {
      id: "bg-2",
      kind: "local_agent",
      description: "Research the webhook retry limits",
      status: "running",
      startedMs,
      outputFile: null,
    },
  ];
  mockBackground.set(runId, tasks);
  return { kind: "background_tasks", tasks };
}

/** A prompt with "subagent" spawns three mock subagents that spawn, work and end in turn (T-087). */
function startSubagents(runId: string) {
  const mk = (id: string, agentType: string, description: string): Subagent => ({
    id,
    agentType,
    description,
    status: "spawning",
    startedMs: Date.now(),
    activity: "",
    background: false,
  });
  const subs = [
    mk("sa-1", "Explore", "Find all Tauri commands"),
    mk("sa-2", "engineer", "Add the Subagents card"),
    mk("sa-3", "code-reviewer", "Review the diff"),
  ];
  startHubSubagent(runId);
  const send = (s: Subagent, patch: Partial<Subagent>, at: number) =>
    setTimeout(() => emit(runId, { kind: "subagent", ...s, ...patch }), at);
  subs.forEach((s, i) => {
    send(s, {}, 300 + i * 400);
    send(s, { status: "running", activity: "Grep invoke_handler" }, 900 + i * 400);
    send(s, { status: "running", activity: "Read src/App.tsx" }, 2200 + i * 400);
    send(s, { status: i === 2 ? "failed" : "done", activity: "" }, 3600 + i * 900);
  });
}

const subHandlers = new Set<(e: SubagentEvent) => void>();
interface MockHub {
  subagent: Subagent;
  events: ProviderEvent[];
  runId: string;
  seq: number;
  timers: ReturnType<typeof setTimeout>[];
}
const hubLogs = new Map<string, MockHub>();
let nextHub = 0;

/** A "subagent" prompt also starts one hub subagent (T-130): a Gemini reviewer whose own events stream to its tab
 * and whose row and card update in the chat. Stop (`cancelSubagent`) ends it early. */
function startHubSubagent(runId: string) {
  const id = `hub-${++nextHub}`;
  const hub: HubSubagentInfo = {
    modelKey: "agy:gemini-carbon",
    model: "Gemini 4 Carbon",
    provider: "antigravity",
    role: "reviewer",
    access: "read",
    place: "chat",
    tokens: 0,
    brief: "Review src/auth/*.ts for token handling bugs.\nReport file:line findings only.",
  };
  const entry: MockHub = {
    subagent: {
      id,
      agentType: "reviewer",
      description: "Review src/auth/*.ts for token handling bugs",
      status: "spawning",
      startedMs: Date.now(),
      activity: "",
      background: false,
      hub,
    },
    events: [],
    runId,
    seq: 0,
    timers: [],
  };
  hubLogs.set(id, entry);
  const patch = (p: Partial<Subagent>, tokens?: number) => {
    const next = { ...entry.subagent, ...p };
    if (tokens !== undefined && next.hub) next.hub = { ...next.hub, tokens };
    entry.subagent = next;
    emit(runId, { kind: "subagent", ...next });
  };
  const inner = (ev: ProviderEvent) => {
    entry.events.push(ev);
    subHandlers.forEach((h) => h({ subagentId: id, seq: ++entry.seq, event: ev }));
  };
  const at = (ms: number, f: () => void) => entry.timers.push(setTimeout(f, ms));
  const answer =
    "The refresh path awaits two calls without a lock, so two tabs can both refresh and one token is revoked.".split(
      " ",
    );
  at(300, () => patch({}));
  at(700, () => {
    patch({ status: "running" });
    inner({ kind: "started", model: hub.model, session_id: id });
    inner({ kind: "thinking_started" });
    inner({
      kind: "thinking_delta",
      text: "Start with session.ts since the refresh logic lives there, then verify.ts.",
    });
  });
  at(1500, () => {
    inner({ kind: "tool_use", tool: "Read", detail: "src/auth/session.ts" });
    patch({ activity: "Read src/auth/session.ts" }, 2100);
  });
  at(2100, () => {
    inner({ kind: "tool_use", tool: "Read", detail: "src/auth/verify.ts" });
    patch({ activity: "Read src/auth/verify.ts" }, 4300);
  });
  at(2700, () => inner({ kind: "tool_use", tool: "Search", detail: "refreshToken(: 6 hits" }));
  answer.forEach((w, i) => at(3000 + i * 120, () => inner({ kind: "text_delta", text: w + " " })));
  const end = 3000 + answer.length * 120 + 300;
  at(end, () => {
    inner({ kind: "done", response: answer.join(" ") });
    patch({ status: "done", activity: "" }, 8200);
  });
}

/** What a hub subagent's tab loads first (T-130). */
export const listChatSubagents = (): Promise<Subagent[]> => Promise.resolve([]);
export const getSubagentLog = (subagentId: string): Promise<SubagentLog> => {
  const e = hubLogs.get(subagentId);
  return e
    ? pause({ subagent: e.subagent, events: [...e.events], seq: e.seq }, 150)
    : Promise.reject("This subagent isn't known any more.");
};

/** Stops a running mock hub subagent (T-130). */
export const mergeSubagent = (_subagentId: string) =>
  Promise.resolve("Applied the writer's changes to the chat's folder as uncommitted changes. (dev mock)");

export const cancelSubagent = (subagentId: string) => {
  const e = hubLogs.get(subagentId);
  if (!e || (e.subagent.status !== "spawning" && e.subagent.status !== "running")) return Promise.resolve(false);
  e.timers.forEach(clearTimeout);
  e.events.push({ kind: "cancelled" });
  subHandlers.forEach((h) => h({ subagentId, seq: ++e.seq, event: { kind: "cancelled" } }));
  e.subagent = { ...e.subagent, status: "stopped", activity: "" };
  emit(e.runId, { kind: "subagent", ...e.subagent });
  return Promise.resolve(true);
};

export const onSubagentEvent = (handler: (e: SubagentEvent) => void) => {
  subHandlers.add(handler);
  return Promise.resolve(() => void subHandlers.delete(handler));
};

/** A prompt with "follow-up" moves its subagent to the background: the reply ends while it works,
 * and when it ends the CLI starts its own next turn to report the result (T-100). */
function startFollowUp(runId: string, afterMs: number, state: { messages: Message[]; modelLabel: string }) {
  const sub: Subagent = {
    id: "sa-bg",
    agentType: "general-purpose",
    description: "Audit the webhook handlers",
    status: "running",
    startedMs: Date.now(),
    activity: "Read src/api/handlers.rs",
    background: true,
  };
  const task: BackgroundTask = {
    id: "bg-sa",
    kind: "local_agent",
    description: sub.description,
    status: "running",
    startedMs: sub.startedMs,
    outputFile: null,
  };
  const text = "The audit is back: two handlers skip the signature check. I fixed both and added tests.";
  const at = (ms: number, ev: ProviderEvent) => setTimeout(() => emit(runId, ev), ms);
  at(250, { kind: "subagent", ...sub });
  at(260, { kind: "background_tasks", tasks: [task] });
  const end = afterMs + 2500;
  at(end, { kind: "subagent", ...sub, status: "done", activity: "" });
  at(end + 10, { kind: "background_tasks", tasks: [] });
  at(end + 200, { kind: "tool_use", tool: "Edit", detail: "src\\api\\handlers.rs" });
  text.split(" ").forEach((w, i) => at(end + 400 + i * 120, { kind: "text_delta", text: w + " " }));
  setTimeout(
    () => {
      state.messages.push({ role: "assistant", text, modelLabel: state.modelLabel });
      emit(runId, { kind: "done", response: text });
    },
    end + 400 + text.split(" ").length * 120 + 200,
  );
}

/** The parts a mock Claude Code chat reports for its window (T-074). */
const MOCK_CONTEXT_PARTS = [
  { name: "System prompt", tokens: 3_500 },
  { name: "System tools", tokens: 8_000 },
  { name: "MCP tools", tokens: 2_600 },
  { name: "MCP server instructions", tokens: 2_600 },
  { name: "Memory files", tokens: 3_100 },
  { name: "Skills", tokens: 9_200 },
  { name: "Messages", tokens: 21_800 },
];
/** Chats whose window Claude Code has reported in this mock session; before that it is unknown (0). */
const mockWindowKnown = new Set<string>();

/** The connectors a mock Claude Code chat reports: one of each state worth showing (T-074). */
const mockMcp = (fixed: boolean): McpServerStatus[] => [
  { name: "github", status: "connected" },
  { name: "linear", status: fixed ? "connected" : "failed" },
  { name: "mail", status: "needs-auth" },
];

/** Mock of the real backend: the sent prompt and its reply join the chat's stored messages, so a reload keeps them. */
export const sendChatMessage = (tool: ChatTool, id: string, prompt: string, mode: PermissionMode): Promise<string> => {
  const runId = `mock-${++nextRun}`;
  const known = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose].find(
    (x) => x.tool === tool && x.id === id,
  );
  const state = getOrCreateState(tool, id, known?.title ?? "Chat");
  state.messages.push({ role: "user", text: prompt });
  if (!prompt.toLowerCase().includes("quota fail") && !prompt.includes("fail")) {
    state.messages.push({ role: "thinking", text: THINKING, thoughtSeconds: 7 });
    state.messages.push({ role: "tool", text: "Read", detail: "src\\components\\ChatView.tsx" });
    state.messages.push({ role: "assistant", text: MOCK_UPDATE, modelLabel: state.modelLabel });
    state.messages.push({ role: "tool", text: "Bash", detail: "npm test", failed: MOCK_FAILURE });
    state.messages.push({ role: "tool", text: "Bash", detail: "npm run typecheck", denied: mode === "ask" });
    state.messages.push({
      role: "assistant",
      text: `Here's a mock reply to "${prompt.slice(0, 40)}", streamed a few words at a time so the view can be checked.`,
      modelLabel: state.modelLabel,
    });
  }
  const words =
    `Here's a mock reply to "${prompt.slice(0, 40)}", streamed a few words at a time so the view can be checked.`.split(
      " ",
    );
  const script: ProviderEvent[] = [
    { kind: "started", model: tool === "claudeCode" ? "claude-opus-5-5" : "", session_id: "" },
    ...(tool === "claudeCode" ? [{ kind: "mcp_servers", servers: mockMcp(false) } as ProviderEvent] : []),
    // The thought starts about 3 s before its summary text arrives, as on Claude 5 models (T-116).
    { kind: "thinking_started" },
    ...Array.from({ length: 15 }, (): ProviderEvent => ({ kind: "thinking_delta", text: "" })),
    ...THINKING.split(" ").map((w): ProviderEvent => ({ kind: "thinking_delta", text: w + " " })),
    { kind: "tool_use", tool: "Read", detail: "src\\components\\ChatView.tsx" },
    ...MOCK_UPDATE.split(" ").map((w): ProviderEvent => ({ kind: "text_delta", text: w + " " })),
    { kind: "tool_use", tool: "Bash", detail: "npm test" },
    { kind: "tool_failed", tool: "Bash", detail: "npm test", error: MOCK_FAILURE },
    { kind: "tool_use", tool: "Bash", detail: "npm run typecheck" },
    ...(mode === "ask" ? [{ kind: "refused", tool: "Bash", detail: "npm run typecheck" } as ProviderEvent] : []),
    ...words.map((w): ProviderEvent => ({ kind: "text_delta", text: w + " " })),
    // A prompt with "background" leaves a command and a subagent running (T-055).
    ...(prompt.toLowerCase().includes("background") ? [backgroundScript(runId)] : []),
    { kind: "usage", input_tokens: 1200, output_tokens: 340, cache_read_tokens: 9000 },
    // A prompt with "cost limit" shows the chat's API cost limit stopping a reply (T-073).
    ...(prompt.toLowerCase().includes("cost limit")
      ? [
          {
            kind: "notice",
            text: "Approaching API cost limit ($4.12 of $5.00, 82%). This chat stops at the limit set in Settings > Job limits.",
          } as ProviderEvent,
          {
            kind: "notice",
            text: "Stopped: API cost limit reached ($5.02 of $5.00). Raise the limit in Settings > Job limits to continue this chat.",
          } as ProviderEvent,
        ]
      : []),
    prompt.toLowerCase().includes("cost limit")
      ? { kind: "cancelled" }
      : prompt.toLowerCase().includes("quota fail")
        ? { kind: "failed", error: "Claude Code usage limit reached (429): 5-hour limit exceeded" }
        : prompt.includes("fail")
          ? { kind: "failed", error: "Claude Code stopped (exit code 1): No conversation found" }
          : { kind: "done", response: "" },
  ];
  // Claude Code reports what fills the window right after a reply (T-074).
  if (tool === "claudeCode" && script[script.length - 1].kind === "done")
    script.push({ kind: "context_usage", categories: MOCK_CONTEXT_PARTS });
  // A prompt with "edit" changes files, so the artifacts card shows (T-064).
  if (prompt.toLowerCase().includes("edit"))
    script.splice(
      2,
      0,
      ...["src\\queue\\retry.rs", "src\\queue\\backoff.rs", "src\\api\\handlers.rs", "tests\\retry_test.rs"].map(
        (detail): ProviderEvent => ({ kind: "tool_use", tool: detail.startsWith("tests") ? "Write" : "Edit", detail }),
      ),
      { kind: "tool_use", tool: "Bash", detail: "cargo test" },
    );
  // A prompt with "plan" works through a task list (T-048), one step every few events.
  if (prompt.toLowerCase().includes("plan")) {
    const subjects = ["Read the send code", "Add the queued state", "Wire the Strata events", "Run the checks"];
    const at = (done: number, current: number): ProviderEvent => ({
      kind: "tasks",
      tasks: subjects.map((subject, i) => ({
        id: String(i + 1),
        subject,
        status: i < done ? "completed" : i === current ? "in_progress" : "pending",
      })),
    });
    const steps = [at(0, -1), at(0, 0), at(1, 1), at(2, 2), at(3, 3), at(4, -1)];
    const gap = Math.max(1, Math.floor((script.length - 2) / steps.length));
    steps.forEach((ev, i) => script.splice(1 + i * (gap + 1), 0, ev));
  }
  devRunningReplies.set(runId, { chatId: id, tool });
  if (prompt.toLowerCase().includes("follow-up")) startFollowUp(runId, 300 + script.length * 180, state);
  else if (prompt.toLowerCase().includes("subagent")) startSubagents(runId);
  timers.set(
    runId,
    script.map((ev, i) =>
      setTimeout(
        () => {
          if (ev.kind === "done" || ev.kind === "failed") devRunningReplies.delete(runId);
          if (ev.kind === "context_usage") mockWindowKnown.add(`${tool}:${id}`);
          emit(runId, ev);
        },
        300 + i * 180,
      ),
    ),
  );
  return pause(runId, 80);
};

function targetLabel(target: SwitchTarget): string {
  if (target.source) {
    const names: Record<LocalSourceId, string> = {
      ollama: "Ollama",
      strata: "Strata",
      freellm: "Central API",
      anthropic: "Anthropic API",
      openai: "OpenAI API",
      xai: "Grok API",
    };
    return `${target.model} (${names[target.source]})`;
  }
  const labels: Record<string, string> = {
    fable: "Fable 5.2",
    opus: "Opus 5.6",
    sonnet: "Sonnet 5.6",
    haiku: "Haiku 5.5",
    "gemini-4-neon": "Gemini 4 Neon",
    "gemini-4-carbon": "Gemini 4 Carbon",
    "gemini-pro-orchestrator": "Orchestrator (Carbon)",
    "claude-opus-5-5": "Claude Opus 5.5 (Antigravity)",
  };
  return labels[target.model] ?? target.model;
}

function buildMockHandoff(tool: ChatTool, id: string, target?: SwitchTarget | null): HandoffInfo {
  const all = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  const c = all.find((x) => x.tool === tool && x.id === id);
  const state = getOrCreateState(tool, id, c?.title ?? "Chat");
  const targetKey = target ? `${target.source ?? target.tool}:${target.model}` : "";
  const isSwitchBack = Boolean(targetKey && state.visitedTargets.includes(targetKey));
  const text = [
    `Goal: ${c?.title ?? "Continue active engineering task"}`,
    "Done: Inspected project layout and summarized earlier replies.",
    "Next: Continue with the user's latest prompt.",
  ].join("\n");
  return {
    status: "ready",
    text,
    tokensEst: 1420,
    fullHistoryTokensEst: 24500,
    updatedMs: Date.now() - 60_000,
    writer: "local: qwen38-27b-64k",
    isSwitchBack,
  };
}

export const getChatHandoff = (tool: ChatTool, id: string, target?: SwitchTarget | null): Promise<HandoffInfo> =>
  pause(buildMockHandoff(tool, id, target), 60);

/** Sample figures for the Context card's "Whole chat" part (T-135). A chat on a local model has no subagents. */
export const getChatSpend = (tool: ChatTool, _id: string): Promise<ChatSpend> =>
  pause(
    {
      main: { inputTokens: 98_400, outputTokens: 13_600, cachedTokens: 1_100_000, costUsd: 0 },
      subagents:
        tool === "hub"
          ? { inputTokens: 0, outputTokens: 0, cachedTokens: 0, costUsd: 0 }
          : { inputTokens: 30_100, outputTokens: 3_900, cachedTokens: 96_000, costUsd: 0.13 },
      subagentCount: tool === "hub" ? 0 : 3,
    },
    60,
  );

export const getChatContext = (tool: ChatTool, id: string) => {
  const handoff = buildMockHandoff(tool, id, null);
  return pause(
    {
      usedTokens: 48_200,
      windowTokens: tool === "claudeCode" && !mockWindowKnown.has(`${tool}:${id}`) ? 0 : 1_000_000,
      exact: tool === "claudeCode",
      messagesTokens: 28_400,
      cachedTokens: tool === "claudeCode" ? 14_200 : 0,
      systemTokens: 19_800,
      handoffTokens: handoff.tokensEst,
      handoffFile: null,
      canCompact: tool === "claudeCode",
      canReset: true,
      modelLabel: getOrCreateState(tool, id, "Chat").modelLabel,
      handoffText: handoff.text,
      ...(tool === "claudeCode" && mockWindowKnown.has(`${tool}:${id}`) ? { categories: MOCK_CONTEXT_PARTS } : {}),
    },
    60,
  );
};

/** Sample totals for the context panel (T-072): nine turns, a model switch to a local model. */
export const getChatStats = (tool: ChatTool, _id: string) => {
  const tokens = [18_400, 22_100, 41_000, 36_300, 52_800, 47_200, 63_900, 58_100, 71_400];
  const start = Date.now() - 40 * 60_000;
  return pause(
    {
      turns: tokens.map((t, i) => ({ tokens: t, startedMs: start + i * 240_000, busyMs: 60_000 + i * 15_000 })),
      turnCount: tokens.length,
      inputTokens: 380_400,
      outputTokens: 32_100,
      cacheReadTokens: 290_700,
      costUsd: tool === "hub" ? null : 0.84,
      busyMs: 18 * 60_000,
      models: [
        {
          tool: "claudeCode" as const,
          source: "anthropicApi",
          model: "claude-opus-5-5",
          turns: 7,
          tokens: 352_000,
          costUsd: 0.84,
          billing: "api" as const,
        },
        {
          tool: "claudeCode" as const,
          source: "ollama",
          model: "qwen4-coder:30b",
          turns: 2,
          tokens: 60_500,
          costUsd: null,
          billing: "local" as const,
        },
      ],
      complete: true,
      unreported: [],
    },
    80,
  );
};

export const refreshChatHandoff = (tool: ChatTool, id: string): Promise<HandoffInfo> =>
  pause(buildMockHandoff(tool, id, null), 120);

export const switchChatModel = (
  tool: ChatTool,
  id: string,
  target: SwitchTarget,
  carry: SwitchCarry,
  prompt: string,
  mode: PermissionMode,
  _resetContext = false,
): Promise<SwitchChatResult> => {
  const all = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  const c = all.find((x) => x.tool === tool && x.id === id);
  const prevState = getOrCreateState(tool, id, c?.title ?? "Chat");
  const activeTool: ChatTool = target.source ? (target.engine === "plain" ? "hub" : "claudeCode") : target.tool;
  const activeVia = target.source
    ? `${target.model} via ${
        {
          ollama: "Ollama",
          strata: "Strata",
          freellm: "Central API",
          anthropic: "Anthropic API",
          openai: "OpenAI API",
          xai: "Grok API",
        }[target.source]
      }`
    : null;
  const handoff = buildMockHandoff(tool, id, target);
  const newLabel = targetLabel(target);
  const carrySummary = carry === "handoff" ? `handoff, ${handoff.tokensEst} tokens` : "full history";
  const marker: Message = {
    role: "switch",
    text: `Switched from ${prevState.modelLabel} to ${newLabel} (${carrySummary})`,
    handoffText: carry === "handoff" ? handoff.text : undefined,
    handoffTokens: carry === "handoff" ? handoff.tokensEst : undefined,
  };
  const threadId = prevState.thread ?? `thread-${id}`;
  const isCrossTool = activeTool !== tool;
  const newId = isCrossTool ? `${activeTool}-new-${++nextRun}` : id;
  const replyText = `Switched to ${newLabel}. Continuing with "${prompt.slice(0, 60)}".`;
  const nextMessages: Message[] = [
    ...prevState.messages,
    marker,
    { role: "user", text: prompt },
    ...(prompt.toLowerCase().includes("quota fail")
      ? []
      : [{ role: "assistant" as const, text: replyText, modelLabel: newLabel }]),
  ];
  const visitedTargets = [...new Set([...prevState.visitedTargets, `${prevState.source ?? tool}:${prevState.model}`])];
  mockChatStates.set(`${activeTool}:${newId}`, {
    messages: nextMessages,
    model: target.model,
    modelLabel: newLabel,
    source: target.source,
    engine: target.engine,
    thread: threadId,
    visitedTargets,
  });
  if (isCrossTool && c) {
    index.loose.unshift({
      tool: activeTool,
      id: newId,
      title: c.title,
      folder: c.folder,
      updatedMs: Date.now(),
      via: activeVia ?? undefined,
      thread: threadId,
    });
  } else if (c) {
    c.via = activeVia ?? undefined;
    c.thread = threadId;
    c.updatedMs = Date.now();
  }
  const runId = `mock-${++nextRun}`;
  const words = replyText.split(" ");
  const script: ProviderEvent[] = [
    { kind: "started", model: target.model, session_id: newId },
    ...(prompt.toLowerCase().includes("quota fail")
      ? [{ kind: "failed", error: "Claude Code usage limit reached (429): 5-hour limit exceeded" } as ProviderEvent]
      : [
          ...words.map((w): ProviderEvent => ({ kind: "text_delta", text: w + " " })),
          ...(mode === "ask" ? [{ kind: "refused", tool: "Bash", detail: "npm run typecheck" } as ProviderEvent] : []),
          { kind: "usage", input_tokens: 900, output_tokens: 180, cache_read_tokens: 1200 } as ProviderEvent,
          { kind: "done", response: "" } as ProviderEvent,
        ]),
  ];
  timers.set(
    runId,
    script.map((ev, i) => setTimeout(() => emit(runId, ev), 250 + i * 140)),
  );
  return pause(
    {
      runId,
      threadId,
      activeTool,
      activeId: isCrossTool ? null : id,
      activeVia,
    },
    80,
  );
};

export const startChat = (
  tool: ChatTool,
  model: string,
  _effort: Effort | null,
  folder: string | null,
  prompt: string,
  mode: PermissionMode,
) => {
  const id = `${tool}-new-${++nextRun}`;
  index.loose.unshift({ tool, id, title: prompt.slice(0, 60), folder, updatedMs: Date.now() });
  return sendChatMessage(tool, id, prompt, mode).then((runId) => {
    setTimeout(() => emit(runId, { kind: "started", model, session_id: id }), 150);
    return runId;
  });
};

export const listModels = (): Promise<ModelCatalog> =>
  pause(
    {
      claude: [
        { id: "fable", label: "Fable 5.2", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "opus", label: "Opus 5.6", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "claude-opus-5-5", label: "Opus 5.5", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "sonnet", label: "Sonnet 5.6", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "haiku", label: "Haiku 5.5", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "opusplan", label: "Opus Plan", efforts: ["low", "medium", "high", "xhigh", "max"] },
      ],
      claudeInstalled: true,
      antigravity: [
        { id: "gemini-4-neon", label: "Gemini 4 Neon", efforts: ["low", "medium", "high", "xhigh"] },
        { id: "gemini-4-carbon", label: "Gemini 4 Carbon", efforts: ["low", "medium", "high"] },
        { id: "gemini-pro-orchestrator", label: "Orchestrator (Carbon)", efforts: [] },
        { id: "claude-opus-5-5", label: "Claude Opus 5.5", efforts: ["low", "medium", "high"] },
      ],
      antigravityError: null,
      codex: [
        { id: "gpt-6-luna", label: "GPT-6-Luna", efforts: ["low", "medium", "high", "xhigh", "max"] },
        { id: "gpt-5.6-luna", label: "GPT-5.6-Luna", efforts: ["low", "medium", "high", "xhigh", "max"] },
      ],
      codexError: null,
      grok: [
        { id: "grok-4.7", label: "Grok 4.7", efforts: ["low", "medium", "high", "xhigh"] },
        { id: "grok-4.6", label: "Grok 4.6", efforts: ["low", "medium", "high", "xhigh"] },
      ],
      grokError: null,
      local: [
        {
          id: "ollama",
          label: "Ollama",
          hint: "local",
          models: [
            { id: "qwen3-coder:30b", label: "qwen3-coder:30b", efforts: [] },
            { id: "qwen2.5vl:7b", label: "qwen2.5vl:7b", efforts: [] },
            { id: "gpt-oss:20b", label: "gpt-oss:20b", efforts: [] },
            { id: "llama3.2:3b", label: "llama3.2:3b", efforts: [] },
          ],
          note: null,
          engines: ["claudeCode", "plain"],
          toolsNote: null,
          modelDetails: {
            "qwen3-coder:30b": "18 GB",
            "qwen2.5vl:7b": "6 GB",
            "gpt-oss:20b": "13 GB",
            "llama3.2:3b": "2 GB",
          },
        },
        {
          id: "strata",
          label: "Strata",
          hint: "local",
          models: [],
          note: "Strata isn't running.",
          engines: ["claudeCode", "plain"],
          toolsNote: null,
        },
        {
          id: "freellm",
          label: "Central API",
          hint: "Through FreeLLMAPI, which picks the model",
          models: [{ id: "auto", label: "Auto", efforts: [] }],
          note: null,
          engines: ["claudeCode", "plain"],
          toolsNote: null,
        },
        {
          id: "anthropic",
          label: "Anthropic API",
          hint: "per token",
          models: [
            { id: "claude-opus-5-5", label: "claude-opus-5-5", efforts: [] },
            { id: "claude-sonnet-5-5", label: "claude-sonnet-5-5", efforts: [] },
            { id: "claude-haiku-5-5", label: "claude-haiku-5-5", efforts: [] },
          ],
          note: null,
          engines: ["claudeCode", "plain"],
          toolsNote: null,
        },
        {
          id: "openai",
          label: "OpenAI API",
          hint: "per token",
          models: [],
          note: "No key saved. Add one in Settings > Providers.",
          engines: ["plain"],
          toolsNote: "Claude Code can't use OpenAI's API.",
        },
        {
          id: "xai",
          label: "Grok API",
          hint: "per token",
          models: [],
          note: "No key saved. Add one in Settings > Providers.",
          engines: ["plain"],
          toolsNote: null,
        },
      ],
    },
    400,
  );

export const setModelOptions = (_fast: boolean, _numCtx: number | null, _keepAlive: string | null) => Promise.resolve();
export const ollamaApplyKeepAlive = (_model: string, _keepAlive: string) => Promise.resolve(true);

export const onChatsChanged = (handler: () => void) => {
  mockListeners.add(handler);
  return Promise.resolve(() => void mockListeners.delete(handler));
};
export const pickFolder = () => pause<string | null>("C:\\Code\\new-project");

/** One mock repository for the branch picker (T-096): the state lives here so a switch sticks. */
const mockRepo = {
  current: "fix/T-095-wrap-long-message-lines",
  dirty: ["M src/components/ChatView.tsx", "M src/styles.css", "?? brain/work/tickets/T-096.md"],
  branches: [
    {
      name: "fix/T-095-wrap-long-message-lines",
      relation: "ahead",
      ahead: 2,
      lockedBy: null,
      inProject: false,
      inWorktree: false,
      usedBy: [],
    },
    { name: "main", relation: "base", ahead: 0, lockedBy: null, inProject: false, inWorktree: false, usedBy: [] },
    {
      name: "feat/T-089-part-5-charts",
      relation: "merged",
      ahead: 0,
      lockedBy: null,
      inProject: false,
      inWorktree: false,
      usedBy: [],
    },
    {
      name: "feat/T-096-branch-picker",
      relation: "ahead",
      ahead: 1,
      lockedBy: null,
      inProject: false,
      inWorktree: false,
      usedBy: [],
    },
    {
      name: "hub/job-142",
      relation: "ahead",
      ahead: 6,
      lockedBy: "job-142",
      inProject: false,
      inWorktree: false,
      usedBy: [],
    },
  ] as Omit<BranchInfo, "current">[],
};
const mockBranchList = (folder: string): BranchList =>
  folder.toLowerCase().includes("notes")
    ? { isRepo: false, current: null, base: null, branches: [], hasCommits: false, dirtyCount: 0, dirtyFiles: [] }
    : {
        isRepo: true,
        current: mockRepo.current,
        base: "main",
        branches: mockRepo.branches.map((b) => ({ ...b, current: b.name === mockRepo.current })),
        hasCommits: true,
        dirtyCount: mockRepo.dirty.length,
        dirtyFiles: mockRepo.dirty.slice(0, 8),
      };
export const listBranches = (folder: string) => pause(mockBranchList(folder));
export const switchBranch = (folder: string, branch: string, stash: boolean): Promise<SwitchResult> => {
  const stashed = stash && mockRepo.dirty.length > 0;
  if (stashed) mockRepo.dirty = [];
  mockRepo.current = branch;
  return pause({ list: mockBranchList(folder), stashed });
};
// ---- Chat worktrees and suggestions (T-101) ----
const mockWorktrees: ChatWorktree[] = [];
const mockSetup: Record<string, string> = {};
export const listChatWorktrees = () => pause([...mockWorktrees]);
export const createChatWorktree = (folder: string, base: string, title: string): Promise<CreateWorktreeResult> => {
  const slug =
    title
      .toLowerCase()
      .split(/[^a-z0-9]+/)
      .filter(Boolean)
      .slice(0, 4)
      .join("-") || "chat";
  const worktree: ChatWorktree = {
    path: `C:\\Users\\you\\AppData\\Roaming\\com.oralino.centralhub\\worktrees\\chats\\${slug}`,
    repo: folder,
    branch: `hub/${slug}`,
    base,
    createdMs: Date.now(),
    pr: null,
    removed: false,
    branchDeleted: false,
    note: null,
  };
  mockWorktrees.push(worktree);
  const command = mockSetup[folder.toLowerCase()] ?? "";
  return pause({
    worktree,
    copied: [".env.local"],
    skipped: 0,
    hasIncludeFile: true,
    copyWarning: null,
    setup: command ? { command, ok: true, seconds: 38, tail: "" } : null,
  });
};
type Moved = { tool: ChatTool; id: string; folder: string };
const movedListeners = new Set<(moved: Moved) => void>();
export const onChatMoved = (handler: (moved: Moved) => void) => {
  movedListeners.add(handler);
  return Promise.resolve(() => void movedListeners.delete(handler));
};
const mockFolder = (project: string, branch: string): BranchFolder => {
  const slug = branch.replace(/[^a-z0-9]+/gi, "-").toLowerCase();
  const folder = `C:\\Users\\you\\AppData\\Roaming\\com.oralino.centralhub\\worktrees\\chats\\${slug}`;
  if (!mockWorktrees.some((w) => w.path === folder))
    mockWorktrees.push({
      path: folder,
      repo: project,
      branch,
      base: "main",
      createdMs: Date.now(),
      pr: null,
      removed: false,
      branchDeleted: false,
      note: null,
    });
  return { folder, branch, created: null, brought: 0 };
};
export const openChatBranch = (folder: string, branch: string) => pause(mockFolder(folder, branch));
export const moveChatToBranch = (tool: ChatTool, id: string, branch: string) => {
  const to =
    branch === mockRepo.current
      ? { folder: "C:\\Code\\acme-shop", branch, created: null, brought: 0 }
      : mockFolder("C:\\Code\\acme-shop", branch);
  movedListeners.forEach((f) => f({ tool, id, folder: to.folder }));
  return pause(to);
};
export const createChatBranch = (tool: ChatTool, id: string, name: string, _bring: boolean) => {
  if (mockRepo.branches.some((b) => b.name === name)) return Promise.reject(`A branch named "${name}" already exists.`);
  mockRepo.branches.unshift({
    name,
    relation: "same",
    ahead: 0,
    lockedBy: null,
    inProject: false,
    inWorktree: true,
    usedBy: [],
  });
  return moveChatToBranch(tool, id, name);
};
const findWt = (path: string) => mockWorktrees.find((w) => w.path === path);
const mockSizeMeasured = new Set<string>();
export const chatWorktreeStatus = (path: string, includeSize = true): Promise<WorktreeStatus> => {
  const w = findWt(path);
  if (!w) return Promise.reject("This isn't a worktree the hub made.");
  if (includeSize) mockSizeMeasured.add(path);
  return pause({
    worktree: { ...w },
    exists: !w.removed,
    baseExists: true,
    ahead: 2,
    unpushed: w.pr ? 0 : 2,
    dirtyCount: 0,
    sizeMb: includeSize || mockSizeMeasured.has(path) ? 412 : null,
    sizePartial: false,
  });
};
export const chatWorktreeCreatePr = (path: string) => {
  const w = findWt(path);
  if (!w) return Promise.reject("This isn't a worktree the hub made.");
  const created = w.pr === null;
  w.pr = w.pr ?? 88;
  return pause({ number: w.pr, created });
};
export const chatWorktreeMergeTargets = (_path: string): Promise<MergeTarget[]> =>
  pause([
    { branch: "main", folder: "C:\\Code\\acme-shop", blocked: null },
    { branch: "feat/T-096-branch-picker", folder: null, blocked: null },
    { branch: "hub/job-142", folder: "C:\\…\\worktrees\\job-142", blocked: "used by a build job" },
  ]);
export const chatWorktreeMerge = (path: string, target: string) =>
  pause(`Merged ${findWt(path)?.branch ?? "the branch"} into ${target}. Nothing was pushed.`);
export const chatWorktreeBranchFate = (path: string): Promise<BranchFate> =>
  pause(
    findWt(path)?.pr
      ? { delete: true, reason: "PR #88 is merged on GitHub and has exactly this branch's last commit" }
      : { delete: false, reason: "2 commits are not in main" },
  );
export const removeChatWorktree = (path: string): Promise<BranchFate> => {
  const w = findWt(path);
  if (!w) return Promise.reject("This isn't a worktree the hub made.");
  const del = !!w.pr;
  w.removed = true;
  w.branchDeleted = del;
  w.note = del
    ? `Branch ${w.branch} was deleted because PR #88 is merged.`
    : `Branch ${w.branch} is kept because 2 commits are not in main.`;
  return pause({ delete: del, reason: w.note });
};
export const chatWorktreeSettings = (folder: string): Promise<WorktreeSettings> =>
  pause({
    setupCommand: mockSetup[folder.toLowerCase()] ?? "",
    include: [".env.local"],
    location: "C:\\Users\\you\\AppData\\Roaming\\com.oralino.centralhub\\worktrees\\chats",
  });
export const setChatWorktreeSetup = (folder: string, command: string) => {
  mockSetup[folder.toLowerCase()] = command.trim();
  return pause(undefined);
};

/** Rules of every state, for the browser preview (T-133). */
export const getChatRules = (_tool: ChatTool, _id: string): Promise<RuleSource[]> =>
  pause([
    {
      scope: "global",
      label: "~/.claude/CLAUDE.md",
      path: "C:\\Users\\you\\.claude\\CLAUDE.md",
      tokens: 7900,
      state: "sent",
    },
    { scope: "global", label: "Extra rules", path: null, tokens: 9, state: "sent" },
    { scope: "project", label: "AGENTS.md", path: "C:\\Code\\notes\\AGENTS.md", tokens: 300, state: "native" },
    { scope: "project", label: "GEMINI.md", path: "C:\\Code\\notes\\GEMINI.md", tokens: 0, state: "unreadable" },
  ]);

/** A Claude Code chat sits in a repository, an Antigravity one in a plain folder, a hub chat in a clean repository (T-083). */
export const getChatEnvironment = (tool: ChatTool, _id: string): Promise<ChatEnvironment> =>
  pause(
    tool === "antigravity"
      ? {
          folder: "C:\\Code\\notes",
          folderExists: true,
          isRepo: false,
          branch: null,
          instructions: [
            { name: "CLAUDE.md", found: false },
            { name: "AGENTS.md", found: false },
            { name: "GEMINI.md", found: true },
          ],
        }
      : {
          folder: "C:\\Code\\acme-shop",
          folderExists: true,
          isRepo: true,
          branch: "hub/job-7f3a",
          instructions: [
            { name: "CLAUDE.md", found: true },
            { name: "AGENTS.md", found: true },
            { name: "GEMINI.md", found: false },
          ],
        },
  );

export const getChatChanges = (tool: ChatTool, _id: string): Promise<ChatChanges> => {
  const none = { files: [], added: 0, removed: 0, more: 0, already: 0, sinceMs: Date.now() - 600_000 };
  if (tool === "antigravity") return pause({ ...none, isRepo: false });
  if (tool === "hub") return pause({ ...none, isRepo: true });
  return pause({
    isRepo: true,
    files: [
      { path: "src/billing/webhooks.ts", status: "M", added: 42, removed: 11, modifiedMs: Date.now() - 20_000 },
      { path: "src/billing/queue.ts", status: "M", added: 9, removed: 0, modifiedMs: Date.now() - 95_000 },
      { path: "src/billing/backoff.test.ts", status: "?", added: 31, removed: 0, modifiedMs: Date.now() - 400_000 },
      { path: "src/billing/config.ts", status: "M", added: 3, removed: 3, modifiedMs: Date.now() - 540_000 },
      { path: "docs/old-notes.md", status: "D", added: 0, removed: 14, modifiedMs: null },
      { path: "README.md", status: "M", added: 6, removed: 0, modifiedMs: Date.now() - 1_080_000 },
    ],
    added: 91,
    removed: 28,
    more: 0,
    already: 42,
    sinceMs: Date.now() - 600_000,
  });
};

export const cancelChatRun = (runId: string) => {
  (timers.get(runId) ?? []).forEach(clearTimeout);
  timers.delete(runId);
  const live = devRunningReplies.delete(runId);
  if (live) setTimeout(() => emit(runId, { kind: "cancelled" }), 150);
  return Promise.resolve(live);
};

let mockSteers = 0;
/** Takes a message into a running reply and reports it read two seconds later (T-110). */
export const steerChatRun = (runId: string, _text: string) => {
  if (!devRunningReplies.has(runId)) return Promise.reject("This reply can't take a message while it runs.");
  const id = `mock-steer-${++mockSteers}`;
  setTimeout(() => emit(runId, { kind: "steer_read", id }), 2000);
  return Promise.resolve(id);
};

export const stopBackgroundTask = (runId: string, taskId: string) => {
  const left = (mockBackground.get(runId) ?? []).filter((t) => t.id !== taskId);
  mockBackground.set(runId, left);
  setTimeout(() => emit(runId, { kind: "background_tasks", tasks: left }), 400);
  return Promise.resolve();
};

let mockTicks = 0;
/** Sample output that grows by one line per call, so the task tab shows live refreshing (T-075). */
export const readBackgroundOutput = (_chatId: string, _taskId: string, agent: boolean) => {
  mockTicks += 1;
  if (agent) {
    const steps = [
      "Task: Research the webhook retry limits",
      "Looking in the billing queue first.",
      "→ Grep retry",
      "   ↳ src/billing/queue.ts:41",
      "→ Read src/billing/queue.ts",
      "The delay doubles per attempt and is capped at 30 seconds.",
    ];
    return Promise.resolve({
      found: true,
      text: steps.slice(0, Math.min(mockTicks, steps.length)).join("\n") + "\n",
      truncated: false,
    });
  }
  const lines = Array.from(
    { length: Math.min(mockTicks, 12) },
    (_, i) => `Reply from 127.0.0.1: bytes=32 time<1ms TTL=128 (${i + 1})`,
  );
  return Promise.resolve({ found: true, text: lines.join("\n") + "\n", truncated: false });
};
export const reconnectMcpServer = (runId: string, _server: string) => {
  setTimeout(() => emit(runId, { kind: "mcp_servers", servers: mockMcp(true) }), 700);
  return Promise.resolve();
};

export const onChatEvent = (handler: (e: ChatEvent) => void) => {
  handlers.add(handler);
  return Promise.resolve(() => void handlers.delete(handler));
};

export const listActiveChatRuns = (): Promise<ActiveChatRun[]> => Promise.resolve([]);

/** The team preview (T-144): `?mock=budget` shows the budget card with one handoff and one waiting. */
let teamPending: PendingHandoff[] =
  new URLSearchParams(location.search).get("mock") === "budget"
    ? [
        {
          id: "hub-0123456789ab",
          member: "UI builder",
          memberId: "ui-builder",
          handoff:
            "## Its own handoff\nDone: added the switch and saved the choice.\nLeft: use it when the app starts, add a test.",
          started: true,
        },
        { id: "hub-0123456789ac", member: "Code reviewer", memberId: "code-reviewer", handoff: "", started: false },
      ]
    : [];
let teamLimit = 400_000;
export const getChatTeam = (_tool: ChatTool, _id: string): Promise<ChatTeamStatus> =>
  pause({
    team: null,
    usedTokens: teamPending.length > 0 ? 372_000 : 88_000,
    limitTokens: teamLimit,
    pending: teamPending,
  });
export const chooseTeamBudget = (_tool: ChatTool, _id: string, choice: TeamBudgetChoice): Promise<string> => {
  teamPending = [];
  if (choice === "add") teamLimit += 500_000;
  return pause(choice === "dismiss" ? "" : `Carry on (${choice}).`);
};
