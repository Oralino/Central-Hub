// Shared pieces for hub subagents (T-130): the provider dot, the "provider · role · access" line,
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
  openai: "bg-provider-codex",
  ollama: "bg-provider-ollama",
  strata: "bg-provider-strata",
  freellm: "bg-provider-freellm",
};

export const PROVIDER_LABEL: Record<SubagentProvider, string> = {
  claude: "Claude Code",
  anthropic: "Anthropic API",
  antigravity: "Antigravity",
  codex: "Codex",
  openai: "OpenAI API",
  ollama: "Ollama",
  strata: "Strata",
  freellm: "FreeLLM",
};

/** The provider's colour as a small dot. Decorative: the provider's name always sits next to it. */
export function ProviderDot({ provider }: { provider: SubagentProvider }) {
  return <span aria-hidden="true" className={`inline-block size-2 shrink-0 rounded-full ${DOT_CLASS[provider]}`} />;
}

/** The team member's name; its model for logs saved before teams (T-144). */
export const memberName = (hub: HubSubagentInfo) => hub.member || hub.model;

/** "reviewer · read only": the role the main agent asked for and what that lets the subagent do. */
export const roleAccess = (hub: HubSubagentInfo) =>
  `${hub.role} · ${hub.access === "write" ? "can edit" : "read only"}`;

/** "Antigravity · reviewer · read only", plus "own worktree" for a writer working apart. */
export const hubLine = (hub: HubSubagentInfo) =>
  `${PROVIDER_LABEL[hub.provider]} · ${roleAccess(hub)}${hub.place === "worktree" ? " · own worktree" : ""}`;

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
