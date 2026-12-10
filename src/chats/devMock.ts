// Stand-in for the chat commands so `npm run dev` in a plain browser shows the sidebar tree
// and a transcript. Chosen by client.ts only when __TAURI_INTERNALS__ is absent.
import type { ChatEvent, ChatIndex, ChatSummary, ChatTool, PermissionMode, ProviderEvent, Transcript } from "./api";

const pause = <T>(v: T, ms = 120) => new Promise<T>((r) => setTimeout(() => r(v), ms));
const now = Date.now();
const h = 3_600_000;

function chats(tool: ChatTool, folder: string | null, titles: string[], start: number): ChatSummary[] {
  return titles.map((title, i) => ({ tool, id: `${tool}-${start + i}`, title, folder, updatedMs: now - (start + i) * h }));
}

const hub = "C:\\Documents\\Script\\Central Hub";
const game = "C:\\Code\\pixel-garden";

const index: ChatIndex = {
  folders: [
    {
      key: hub.toLowerCase(),
      path: hub,
      name: "Central Hub",
      updatedMs: now,
      tools: [
        {
          tool: "claudeCode",
          chats: chats("claudeCode", hub, ["Sidebar projects and chats", "Extensions follow-ups", "Trim WebView2 memory", "Add CI", "Scaffold the app", "Provider spikes"], 0),
        },
        { tool: "antigravity", chats: chats("antigravity", hub, ["Plan the job runner", "Antigravity CLI spike"], 2) },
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
  ],
  warnings: [],
};

export const listChats = () => pause(index);

export const loadTranscript = (tool: ChatTool, id: string): Promise<Transcript> => {
  const all = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  const c = all.find((x) => x.tool === tool && x.id === id);
  if (!c) return Promise.reject("This chat is no longer in the list. Refresh and try again.");
  return pause({
    tool,
    id,
    title: c.title,
    folder: c.folder,
    historyAvailable: tool === "claudeCode",
    canContinue: tool !== "antigravity" || id.endsWith("3"),
    truncated: false,
    messages:
      tool === "claudeCode"
        ? [
            { role: "user", text: "Show the real chats in the sidebar." },
            { role: "assistant", text: "I'll read the session files' heads and tails only, so it stays fast." },
            { role: "tool", text: "Read" },
            { role: "assistant", text: "Done: folders, then tools, then chats." },
          ]
        : [],
  });
};

// T-010: a scripted reply so the continued-chat view can be tried in a browser.
let nextRun = 0;
const handlers = new Set<(e: ChatEvent) => void>();
const timers = new Map<string, ReturnType<typeof setTimeout>[]>();
const emit = (runId: string, event: ProviderEvent) => handlers.forEach((h) => h({ runId, event }));

export const sendChatMessage = (tool: ChatTool, _id: string, prompt: string, mode: PermissionMode): Promise<string> => {
  const runId = `mock-${++nextRun}`;
  const words = `Here's a mock reply to "${prompt.slice(0, 40)}", streamed a few words at a time so the view can be checked.`.split(" ");
  const script: ProviderEvent[] = [
    { kind: "started", model: tool === "claudeCode" ? "claude-opus-5-5" : "" },
    { kind: "tool_use", tool: "Read", detail: "src\\components\\ChatView.tsx" },
    ...words.map((w): ProviderEvent => ({ kind: "text_delta", text: w + " " })),
    { kind: "tool_use", tool: "Bash", detail: "npm run typecheck" },
    ...(mode === "ask" ? [{ kind: "refused", tool: "Bash", detail: "npm run typecheck" } as ProviderEvent] : []),
    { kind: "usage", input_tokens: 1200, output_tokens: 340, cache_read_tokens: 9000 },
    prompt.includes("fail") ? { kind: "failed", error: "Claude Code stopped (exit code 1): No conversation found" } : { kind: "done", response: "" },
  ];
  timers.set(
    runId,
    script.map((ev, i) => setTimeout(() => emit(runId, ev), 300 + i * 180)),
  );
  return pause(runId, 80);
};

export const cancelChatRun = (runId: string) => {
  (timers.get(runId) ?? []).forEach(clearTimeout);
  timers.delete(runId);
  setTimeout(() => emit(runId, { kind: "cancelled" }), 150);
  return Promise.resolve();
};

export const onChatEvent = (handler: (e: ChatEvent) => void) => {
  handlers.add(handler);
  return Promise.resolve(() => void handlers.delete(handler));
};
