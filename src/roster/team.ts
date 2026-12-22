// What the Roster, the new-chat panel and a chat's Team row share about a team (T-144): who may
// work in chats, how a member's state reads, and the models Settings > Subagents allowed before.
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

/** A member's state in words, with the tone its text takes. `status` is null while it is checked. */
export function memberState(
  a: AgentSpec,
  status: MemberStatus | null,
  chatsOn: boolean,
): { word: string; detail: string; tone: "ok" | "warn" | "muted" } {
  if (!status) return { word: "Checking…", detail: "", tone: "muted" };
  if (status.state === "notFound") return { word: "Model not found", detail: status.reason ?? "", tone: "warn" };
  if (status.state === "unavailable") return { word: "Can't work here", detail: status.reason ?? "", tone: "warn" };
  const meta = PROVIDER_META[a.provider];
  const where = chatsOn && inChats(a) ? "Chats and build jobs" : "Build jobs only";
  if (status.exhausted) return { word: "Out of quota", detail: where, tone: "warn" };
  const cost = meta.billed
    ? "$ billed per use"
    : status.quotaLeft !== null
      ? `${Math.round(status.quotaLeft)}% quota left`
      : a.provider === "ollama" || a.provider === "strata"
        ? "runs on this PC"
        : null;
  return { word: "Ready", detail: cost ? `${where} · ${cost}` : where, tone: "ok" };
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
