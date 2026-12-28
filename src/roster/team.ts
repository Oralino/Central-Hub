// What the Roster, the new-chat panel and a chat's Team row share about a team (T-144): who may
// work in chats, what a member's row says, and the models Settings > Subagents allowed before.
// Pure, so it can be tested; the core decides the same things in `src-tauri/src/subagents/team.rs`.
import {
  PROVIDER_META,
  ROLE_KIND_LABELS,
  guessRoleKind,
  isOrchestratorAgent,
  slugifyId,
  type AgentSpec,
  type MemberStatus,
  type ProviderKind,
  type RoleKind,
  type RosterPreset,
} from "./api.ts";

/** The team id of a chat started with "No team". */
export const NO_TEAM = "none";

export const kindOf = (a: AgentSpec): RoleKind => a.roleKind ?? guessRoleKind(a.role);
export const kindLabel = (a: AgentSpec) => ROLE_KIND_LABELS[kindOf(a)];
/** What the role lets a member do; the core enforces it. */
export const canDo = (a: AgentSpec) => (kindOf(a) === "writer" ? "Edits files" : "Reads only");

/** Whether chats may use the member: the owner's choice, else yes unless it bills per use. */
export const inChats = (a: AgentSpec) => a.useInChats ?? !PROVIDER_META[a.provider].billed;

export const membersOf = (team: RosterPreset | undefined) => team?.agents.filter((a) => !isOrchestratorAgent(a)) ?? [];

/** What a member's row says at its end: what it costs or has left, or what is wrong. `status` is null while it is checked. */
export function memberNote(a: AgentSpec, status: MemberStatus | null): { text: string; warn: boolean } {
  if (!status) return { text: "Checking…", warn: false };
  if (status.state !== "ready") return { text: "Can't work", warn: true };
  if (status.exhausted) return { text: "Out of quota", warn: true };
  if (PROVIDER_META[a.provider].billed) return { text: "$ per use", warn: false };
  if (status.quotaLeft !== null) return { text: `${Math.round(status.quotaLeft)}% quota left`, warn: false };
  if (a.provider === "ollama" || a.provider === "strata") return { text: "On this PC", warn: false };
  if (a.provider === "router") return { text: "API providers", warn: false };
  return { text: a.provider === "freeLlmApi" ? "Free gateway" : "Ready", warn: false };
}

/** The members the Roster's answer names: each is in one list only, the worst first. */
export function teamHealth(team: RosterPreset, statuses: Map<string, MemberStatus> | null) {
  const members = membersOf(team);
  const broken = members.filter((a) => (statuses?.get(a.id)?.state ?? "ready") !== "ready");
  const exhausted = members.filter((a) => !broken.includes(a) && !!statuses?.get(a.id)?.exhausted);
  const switchedOff = members.filter((a) => !broken.includes(a) && !exhausted.includes(a) && !inChats(a));
  return { total: members.length, broken, exhausted, switchedOff };
}

/** Who can help in a chat now, and how many can't and why, for the new-chat panel. */
export function chatHelpers(team: RosterPreset | undefined, statuses: Map<string, MemberStatus> | null) {
  const members = membersOf(team);
  const on = members.filter(inChats);
  const broken = (a: AgentSpec) => {
    const s = statuses?.get(a.id);
    return !!s && (s.state !== "ready" || s.exhausted);
  };
  return {
    ready: on.filter((a) => !broken(a)),
    switchedOff: members.length - on.length,
    broken: on.filter(broken).length,
  };
}

const PREFIXES: [string, ProviderKind][] = [
  ["claude:", "claudeCode"],
  ["agy:", "antigravity"],
  ["codex:", "codex"],
  ["local:ollama:", "ollama"],
  ["local:strata:", "strata"],
  ["local:freellm:", "freeLlmApi"],
  ["local:router:", "router"],
  ["api:anthropic:", "anthropicApi"],
];

/**
 * The models the old Settings > Subagents allowed by hand that `team` doesn't have, as members
 * ready to add: read only ones as reviewers, the others as writers. Models it left Off, or never
 * set, are not offered.
 */
export function legacyMembers(models: Record<string, "off" | "read" | "write">, team: RosterPreset): AgentSpec[] {
  const taken = new Set(team.agents.map((a) => a.id));
  return Object.entries(models).flatMap(([key, access]) => {
    const [prefix, provider] = PREFIXES.find(([p]) => key.startsWith(p)) ?? [];
    if (!prefix || !provider || access === "off") return [];
    const model = key.slice(prefix.length);
    if (membersOf(team).some((a) => a.provider === provider && a.model === model)) return [];
    const id = freeId(slugifyId(model, "member"), taken);
    taken.add(id);
    return [
      {
        id,
        role: model.slice(0, 60),
        roleKind: access === "read" ? "reviewer" : "writer",
        provider,
        model,
        effort: null,
        harness: PROVIDER_META[provider].defaultHarness,
        count: 1,
        useInChats: true,
      } satisfies AgentSpec,
    ];
  });
}

/** `base`, or `base-2`, `base-3`… when it is taken. */
export function freeId(base: string, taken: ReadonlySet<string>): string {
  if (!taken.has(base)) return base;
  let n = 2;
  while (taken.has(`${base}-${n}`)) n += 1;
  return `${base}-${n}`;
}
