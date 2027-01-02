// Shared pieces for hub subagents (T-130): the provider dot, the "provider, role, access" line,
// the state words, and the call that opens a subagent's tab. Used by the Team row, the inline cards
// and the subagent tab, so they all say the same thing the same way.
import type { HubSubagentInfo, Subagent, SubagentProvider } from "../chats/api";
import { openArtifact } from "../artifacts/store";
import type { Status } from "../ui/StatusDot";

const DOT_CLASS: Record<SubagentProvider, string> = {
  claude: "bg-provider-claude",
  anthropic: "bg-provider-claude",
  antigravity: "bg-provider-antigravity",
  codex: "bg-provider-codex",
  grok: "bg-provider-grok",
  openai: "bg-provider-codex",
  xai: "bg-provider-grok",
  ollama: "bg-provider-ollama",
  strata: "bg-provider-strata",
  freellm: "bg-provider-freellm",
};

export const PROVIDER_LABEL: Record<SubagentProvider, string> = {
  claude: "Claude Code",
  anthropic: "Anthropic API",
  antigravity: "Antigravity",
  codex: "Codex",
  grok: "Grok",
  openai: "OpenAI API",
  xai: "Grok API",
  ollama: "Ollama",
  strata: "Strata",
  freellm: "Central API",
};

/** The provider's colour as a small dot. Decorative: the provider's name always sits next to it. */
export function ProviderDot({ provider }: { provider: SubagentProvider }) {
  return <span aria-hidden="true" className={`inline-block size-2 shrink-0 rounded-full ${DOT_CLASS[provider]}`} />;
}

/** The team member's name; its model for logs saved before teams (T-144). */
export const memberName = (hub: HubSubagentInfo) => hub.member || hub.model;

/** "reviewer, read only": the role the main agent asked for and what that lets the subagent do. */
export const roleAccess = (hub: HubSubagentInfo) => `${hub.role}, ${hub.access === "write" ? "can edit" : "read only"}`;

/** "Antigravity, reviewer, read only", plus "own worktree" for a writer working apart. */
export const hubLine = (hub: HubSubagentInfo) =>
  `${PROVIDER_LABEL[hub.provider]}, ${roleAccess(hub)}${hub.place === "worktree" ? ", own worktree" : ""}`;

/** A subagent's state as a StatusDot status and a word. */
export const SUBAGENT_STATE: Record<Subagent["status"], { status: Status; word: string }> = {
  spawning: { status: "queued", word: "Starting" },
  running: { status: "running", word: "Running" },
  done: { status: "done", word: "Done" },
  failed: { status: "failed", word: "Failed" },
  stopped: { status: "idle", word: "Stopped" },
};

export const isLive = (s: Subagent) => s.status === "spawning" || s.status === "running";

/** Opens a subagent's conversation in the side panel, as a tab of the chat it came from. */
export function openSubagentTab(chatKey: string, sub: Subagent) {
  openArtifact({
    kind: "subagent",
    root: "",
    subagentId: sub.id,
    chatKey,
    hub: !!sub.hub,
    title: (sub.hub && memberName(sub.hub)) || sub.description || sub.agentType || "Subagent",
  });
}

/** A finished worktree writer whose changes still wait to be merged (T-149): its card stays open.
 * The core keeps "ready" on a writer that changed nothing and says so in its note. */
export const needsOwner = (s: Subagent) =>
  (s.hub?.merge === "ready" || s.hub?.merge === "merging") && !/didn't change anything/i.test(s.hub.mergeNote ?? "");

/** "3 subagents done", or "Subagents: 2 done, 1 failed" when not all went well (T-149). */
export function subagentsLine(subs: Subagent[]): string {
  const count = (status: Subagent["status"]) => subs.filter((s) => s.status === status).length;
  const done = count("done");
  if (done === subs.length) return `${done} ${done === 1 ? "subagent" : "subagents"} done`;
  const words = [
    [done, "done"],
    [count("failed"), "failed"],
    [count("stopped"), "stopped"],
  ] as const;
  return `Subagents: ${words
    .filter(([n]) => n > 0)
    .map(([n, word]) => `${n} ${word}`)
    .join(", ")}`;
}
