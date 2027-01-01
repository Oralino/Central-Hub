// Routing rules (T-093, Settings > Build-job workers): an ordered list of rules that pick the
// agent, reviewer and QA agent for a task the orchestrator did not address, a default fallback,
// and a "Test routing" panel that asks the engine's own resolver where a sample task would go.
// The first enabled rule that matches wins. Rules save through the Settings save path.
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Badge,
  Button,
  Callout,
  Chip,
  ConfirmDialog,
  Dialog,
  EmptyState,
  Field,
  FormField,
  Icon,
  inputClass,
  ProviderMark,
  textareaClass,
  toProvider,
  Toggle,
} from "../ui";
import { RoutedBadge } from "../jobs/RoutedBadge";
import { api as rosterApi } from "../roster/client";
import { guessRoleKind, isOrchestratorAgent, type RosterPreset } from "../roster/api";
import { api } from "./client";
import {
  errorText,
  TASK_KINDS,
  type RoutingConfig,
  type RoutingPreview,
  type RoutingRule,
  type RoutingWorker,
  type TaskKind,
} from "./api";

const MAX_RULES = 50;
const MAX_LIST = 20;

type AgentOption = RoutingWorker & { roleKind: "writer" | "reviewer" | "qa" };

/** The agents of a roster as a job would get them: one per count, orchestrator left out. */
function expandRoster(preset: RosterPreset | undefined): AgentOption[] {
  if (!preset) return [];
  return preset.agents
    .filter((a) => !isOrchestratorAgent(a))
    .flatMap((a) =>
      Array.from({ length: Math.max(1, a.count || 1) }, (_, i) => ({
        id: a.count > 1 ? `${a.id}-${i + 1}` : a.id,
        role: a.count > 1 ? `${a.role} #${i + 1}` : a.role,
        provider: a.provider,
        model: a.model,
        roleKind: a.roleKind ?? guessRoleKind(a.role),
      })),
    );
}

function splitList(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of text.split(/[,\n]/)) {
    const item = raw.trim();
    if (item && !seen.has(item.toLowerCase())) {
      seen.add(item.toLowerCase());
      out.push(item);
    }
  }
  return out;
}

/** The same limits the core enforces, so a bad glob is reported before saving. */
function globProblem(pattern: string): string | null {
  if (pattern.length > 200) return `"${pattern.slice(0, 24)}…" is too long (200 characters at most).`;
  if (/[[\]{}]/.test(pattern)) return `"${pattern}" uses [ ] or { }; only *, ** and ? are supported.`;
  const segments = pattern.replace(/\\/g, "/").split("/");
  if (segments.includes("..")) return `"${pattern}" cannot contain "..".`;
  if (segments.some((s) => s.includes("**") && s !== "**")) return `"${pattern}": ** must be a whole folder name.`;
  if (segments.filter((s) => s === "**").length > 4) return `"${pattern}" has more than 4 "**".`;
  return null;
}

function newRuleId(): string {
  return `rule-${Date.now().toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`;
}

function emptyRule(): RoutingRule {
  return {
    id: newRuleId(),
    name: "",
    enabled: true,
    when: { kinds: [], roles: [], keywords: [], paths: [] },
    agent: null,
    reviewer: null,
    qa: null,
  };
}

function AgentChip({ target, agents }: { target: string | null; agents: AgentOption[] }) {
  if (!target) return <span className="text-text-muted">No change</span>;
  const found = agents.find((a) => a.id === target || a.role.toLowerCase() === target.toLowerCase());
  if (!found) {
    return (
      <span className="inline-flex items-center gap-1 text-warning" title="Not in the selected roster">
        <Icon name="alert" size={12} />
        <span className="truncate font-mono text-[11px]">{target}</span>
      </span>
    );
  }
  const provider = toProvider(found.provider);
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      {provider && <ProviderMark provider={provider} size="sm" />}
      <span className="truncate text-text">{found.role}</span>
    </span>
  );
}

function RuleSummary({ rule }: { rule: RoutingRule }) {
  const { kinds, roles, keywords, paths } = rule.when;
  const entries: { key: string; label: string; mono: boolean }[] = [
    ...kinds.map((k) => ({ key: `k-${k}`, label: k, mono: false })),
    ...roles.map((r) => ({ key: `r-${r}`, label: `role ${r}`, mono: false })),
    ...keywords.map((k) => ({ key: `w-${k}`, label: k, mono: true })),
    ...paths.map((p) => ({ key: `p-${p}`, label: p, mono: true })),
  ];
  if (entries.length === 0) return <Badge icon="list">Matches everything</Badge>;
  const shown = entries.slice(0, 5);
  return (
    <>
      {shown.map((e) => (
        <Badge key={e.key} mono={e.mono}>
          {e.label}
        </Badge>
      ))}
      {entries.length > shown.length && <Badge>{`+${entries.length - shown.length}`}</Badge>}
    </>
  );
}

function AgentSelect({
  control,
  value,
  onChange,
  agents,
  empty,
}: {
  control: object;
  value: string | null;
  onChange: (v: string | null) => void;
  agents: AgentOption[];
  empty: string;
}) {
  const known = value === null || agents.some((a) => a.id === value);
  return (
    <select
      {...control}
      value={value ?? ""}
      onChange={(e) => onChange(e.target.value || null)}
      className={inputClass()}
    >
      <option value="">{empty}</option>
      {!known && <option value={value ?? ""}>{`${value} (not in this roster)`}</option>}
      {agents.map((a) => (
        <option key={a.id} value={a.id}>
          {`${a.role} (${a.provider}, ${a.model})`}
        </option>
      ))}
    </select>
  );
}

function RuleEditor({
  initial,
  isNew,
  agents,
  onCancel,
  onSave,
}: {
  initial: RoutingRule;
  isNew: boolean;
  agents: AgentOption[];
  onCancel: () => void;
  onSave: (rule: RoutingRule) => Promise<boolean>;
}) {
  const [name, setName] = useState(initial.name);
  const [kinds, setKinds] = useState<TaskKind[]>(initial.when.kinds);
  const [keywords, setKeywords] = useState(initial.when.keywords.join(", "));
  const [paths, setPaths] = useState(initial.when.paths.join("\n"));
  const [roles, setRoles] = useState(initial.when.roles.join(", "));
  const [agent, setAgent] = useState(initial.agent);
  const [reviewer, setReviewer] = useState(initial.reviewer);
  const [qa, setQa] = useState(initial.qa);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const writers = agents.filter((a) => a.roleKind === "writer");
  const reviewers = agents.filter((a) => a.roleKind === "reviewer");
  const qaAgents = agents.filter((a) => a.roleKind === "qa");

  const submit = async () => {
    const trimmed = name.trim();
    if (!trimmed) return setError("Give the rule a name.");
    if (trimmed.length > 60) return setError("The name can have 60 characters at most.");
    const when = {
      kinds,
      roles: splitList(roles),
      keywords: splitList(keywords),
      paths: splitList(paths),
    };
    for (const [list, label] of [
      [when.roles, "roles"],
      [when.keywords, "keywords"],
      [when.paths, "paths"],
    ] as const) {
      if (list.length > MAX_LIST) return setError(`Use ${MAX_LIST} ${label} at most.`);
    }
    if (when.keywords.some((k) => k.length > 200)) return setError("A keyword can have 200 characters at most.");
    for (const p of when.paths) {
      const problem = globProblem(p);
      if (problem) return setError(problem);
    }
    setError(null);
    setSaving(true);
    const ok = await onSave({ ...initial, name: trimmed, when, agent, reviewer, qa });
    setSaving(false);
    if (!ok) setError("The rule could not be saved. The reason is shown in Settings.");
  };

  return (
    <Dialog
      open
      onClose={onCancel}
      title={isNew ? "Add routing rule" : `Edit rule: ${initial.name}`}
      description="A task goes to the first enabled rule where every filled-in field matches. Fields left empty are not checked."
      size="lg"
      closeDisabled={saving}
      onSubmit={submit}
      footer={
        <>
          <Button onClick={onCancel} disabled={saving}>
            Discard changes
          </Button>
          <Button variant="primary" type="submit" busy={saving}>
            Save rule
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        <Field
          label="Name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Auth and login work"
          maxLength={60}
          autoFocus
        />
        <div className="flex flex-col gap-1.5">
          <span className="text-[12px] text-text-secondary">Task kinds</span>
          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Task kinds">
            {TASK_KINDS.map((k) => (
              <Chip
                key={k}
                pressed={kinds.includes(k)}
                onToggle={() => setKinds((cur) => (cur.includes(k) ? cur.filter((x) => x !== k) : [...cur, k]))}
              >
                {kinds.includes(k) && <Icon name="check" size={12} />}
                {k}
              </Chip>
            ))}
          </div>
          <span className="text-[11px] text-text-muted">
            The orchestrator tags a task with its kind. Any one may match.
          </span>
        </div>
        <FormField
          label="Keywords"
          hint="Separate with commas or new lines. Matched anywhere in the title and description, ignoring case."
        >
          {(control) => (
            <textarea
              {...control}
              rows={2}
              value={keywords}
              onChange={(e) => setKeywords(e.target.value)}
              placeholder="login, oauth, session"
              className={`${textareaClass} font-mono text-[12px]`}
            />
          )}
        </FormField>
        <FormField
          label="Paths"
          hint="One pattern per line. * stays in a folder, ** spans folders, ? is one character. Matches any path the task touches or names."
        >
          {(control) => (
            <textarea
              {...control}
              rows={2}
              value={paths}
              onChange={(e) => setPaths(e.target.value)}
              placeholder={"src/auth/**\n*.css"}
              className={`${textareaClass} font-mono text-[12px]`}
            />
          )}
        </FormField>
        <Field
          label="Role the orchestrator names (optional)"
          mono
          value={roles}
          onChange={(e) => setRoles(e.target.value)}
          placeholder="Backend builder"
          hint="Separate with commas."
        />
        <div className="grid grid-cols-3 gap-3 border-t border-line pt-3.5">
          <FormField label="Writes the task">
            {(control) => (
              <AgentSelect
                control={control}
                value={agent}
                onChange={setAgent}
                agents={writers}
                empty="No change (default agent)"
              />
            )}
          </FormField>
          <FormField label="Reviewer">
            {(control) => (
              <AgentSelect
                control={control}
                value={reviewer}
                onChange={setReviewer}
                agents={reviewers}
                empty="Job default"
              />
            )}
          </FormField>
          <FormField label="QA agent">
            {(control) => (
              <AgentSelect control={control} value={qa} onChange={setQa} agents={qaAgents} empty="Job default" />
            )}
          </FormField>
        </div>
        <p className="text-[11px] text-text-muted">
          A reviewer on the writer's provider and model is still refused: a rule cannot skip that check.
        </p>
        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}

function TestRouting({ workers }: { workers: AgentOption[] }) {
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [kind, setKind] = useState<TaskKind | "">("");
  const [files, setFiles] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<RoutingPreview | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      setResult(
        await api.routingPreview({
          title: title.trim(),
          description: description.trim(),
          kind: kind || null,
          files: splitList(files),
          workers,
        }),
      );
    } catch (e) {
      setResult(null);
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const provider = result ? toProvider(result.provider) : null;
  return (
    <div className="space-y-3 border-t border-line pt-3">
      <div>
        <div className="text-[13px] text-text">Test routing</div>
        <div className="text-[11px] text-text-muted">
          Asks the same resolver the engine uses, with your saved rules. Who is busy is ignored.
        </div>
      </div>
      <div className="grid grid-cols-[minmax(0,1fr)_140px] items-start gap-2">
        <Field
          label="Task title"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          placeholder="Fix login redirect"
        />
        <FormField label="Kind">
          {(control) => (
            <select
              {...control}
              value={kind}
              onChange={(e) => setKind(e.target.value as TaskKind | "")}
              className={inputClass()}
            >
              <option value="">Not given</option>
              {TASK_KINDS.map((k) => (
                <option key={k} value={k}>
                  {k}
                </option>
              ))}
            </select>
          )}
        </FormField>
      </div>
      <FormField label="Description">
        {(control) => (
          <textarea
            {...control}
            rows={2}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder="Paths in the text, like src/auth/login.ts, count as touched files."
            className={textareaClass}
          />
        )}
      </FormField>
      <div className="grid grid-cols-[minmax(0,1fr)_auto] items-end gap-2">
        <Field
          label="Files (optional)"
          mono
          value={files}
          onChange={(e) => setFiles(e.target.value)}
          placeholder="src/auth/login.ts, docs/guide.md"
        />
        <Button size="sm" className="mb-[3px] max-sm:mb-0" icon="play" busy={busy} onClick={run}>
          Test
        </Button>
      </div>
      {error && <Callout tone="danger">{error}</Callout>}
      {result && (
        <div className="flex flex-col gap-2 rounded-md border border-line bg-surface-sunk p-3" aria-live="polite">
          <div className="flex flex-wrap items-center gap-2 text-[13px] text-text">
            <span>Would go to</span>
            {provider && <ProviderMark provider={provider} size="sm" />}
            <span className="font-medium">{result.agentName}</span>
            <span className="font-mono text-[11px] text-text-muted">{`${result.provider}, ${result.model}`}</span>
          </div>
          <div className="flex flex-wrap items-center gap-2 text-[12px] text-text-secondary">
            <RoutedBadge
              info={{ source: result.source, ruleId: result.ruleId, ruleName: result.ruleName, reason: result.reason }}
            />
            <span>{result.reason}</span>
          </div>
          <div className="grid grid-cols-2 gap-2 text-[12px] text-text-secondary">
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="text-text-muted">Reviewer</span>
              {result.reviewer ? (
                <span className="truncate text-text">{`${result.reviewer.name} (${result.reviewer.provider}, ${result.reviewer.model})`}</span>
              ) : (
                <span className="text-text-muted">none picked</span>
              )}
            </div>
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="text-text-muted">QA</span>
              {result.qa ? (
                <span className="truncate text-text">{`${result.qa.name} (${result.qa.provider}, ${result.qa.model})`}</span>
              ) : (
                <span className="text-text-muted">the repo's own checks</span>
              )}
            </div>
          </div>
          {result.warnings.map((w) => (
            <Callout key={w} tone="warning">
              {w}
            </Callout>
          ))}
        </div>
      )}
    </div>
  );
}

export function RoutingRules({
  routing,
  onChange,
}: {
  routing: RoutingConfig;
  onChange: (next: RoutingConfig, message: string) => Promise<boolean>;
}) {
  const [rosters, setRosters] = useState<RosterPreset[]>([]);
  const [rosterId, setRosterId] = useState<string>("");
  const [editing, setEditing] = useState<{ rule: RoutingRule; isNew: boolean } | null>(null);
  const [deleting, setDeleting] = useState<RoutingRule | null>(null);

  useEffect(() => {
    let alive = true;
    rosterApi
      .listRosters()
      .then((list) => {
        if (!alive) return;
        setRosters(list);
        setRosterId((cur) => (list.some((r) => r.id === cur) ? cur : (list[0]?.id ?? "")));
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const agents = useMemo(() => expandRoster(rosters.find((r) => r.id === rosterId)), [rosters, rosterId]);
  const writers = agents.filter((a) => a.roleKind === "writer");

  const { rules } = routing;
  const update = useCallback(
    (nextRules: RoutingRule[], message: string) => onChange({ ...routing, rules: nextRules }, message),
    [onChange, routing],
  );
  const move = (index: number, by: -1 | 1) => {
    const next = [...rules];
    [next[index], next[index + by]] = [next[index + by], next[index]];
    void update(next, "Rule order saved.");
  };

  return (
    <div className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
      <div className="flex items-start justify-between gap-4">
        <div>
          <div className="text-[13px] text-text">Routing rules</div>
          <div className="text-[11px] text-text-muted">
            Decide who takes a task when the orchestrator names no agent or role. The first enabled rule that matches
            wins, so order matters. A rule can also pick the reviewer and QA agent.
          </div>
        </div>
        {/* As tall as the title's line, so the button stays level with it at the phone's larger size too. */}
        <span className="flex h-4.5 shrink-0 items-center">
          <Button
            size="sm"
            icon="plus"
            disabled={rules.length >= MAX_RULES}
            tooltip={rules.length >= MAX_RULES ? `At most ${MAX_RULES} rules` : undefined}
            onClick={() => setEditing({ rule: emptyRule(), isNew: true })}
          >
            Add rule
          </Button>
        </span>
      </div>

      {rosters.length > 1 && (
        <FormField label="Roster used for the pickers and the test" id="routing-roster">
          {(control) => (
            <select
              {...control}
              value={rosterId}
              onChange={(e) => setRosterId(e.target.value)}
              className={inputClass()}
            >
              {rosters.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name}
                </option>
              ))}
            </select>
          )}
        </FormField>
      )}

      {rules.length === 0 ? (
        <EmptyState icon="filter" title="No rules yet">
          No rules yet. Tasks go to the default agent.
        </EmptyState>
      ) : (
        <ol className="divide-y divide-line rounded-md border border-line" aria-label="Routing rules in order">
          {rules.map((rule, i) => (
            <li
              key={rule.id}
              className={`flex items-start gap-3 px-3 py-2.5 max-sm:flex-wrap ${rule.enabled ? "" : "opacity-60"}`}
            >
              <span className="mt-0.5 w-5 shrink-0 font-mono text-[11px] text-text-muted tabular-nums">{i + 1}</span>
              <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex items-center gap-2">
                  <span className="truncate text-[13px] text-text">{rule.name}</span>
                  {!rule.enabled && <Badge icon="pause">Off</Badge>}
                </div>
                <div className="flex flex-wrap items-center gap-1">
                  <RuleSummary rule={rule} />
                </div>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] text-text-secondary">
                  <span className="flex min-w-0 items-center gap-1.5">
                    <span className="text-text-muted">Writer</span>
                    <AgentChip target={rule.agent} agents={agents} />
                  </span>
                  <span className="flex min-w-0 items-center gap-1.5">
                    <span className="text-text-muted">Reviewer</span>
                    <AgentChip target={rule.reviewer} agents={agents} />
                  </span>
                  <span className="flex min-w-0 items-center gap-1.5">
                    <span className="text-text-muted">QA</span>
                    <AgentChip target={rule.qa} agents={agents} />
                  </span>
                </div>
              </div>
              <div className="-mt-1 flex shrink-0 items-center gap-0.5 max-sm:w-full max-sm:pl-8">
                <Toggle
                  checked={rule.enabled}
                  aria-label={`Rule ${rule.name} is ${rule.enabled ? "on" : "off"}`}
                  onChange={(on) =>
                    void update(
                      rules.map((r) => (r.id === rule.id ? { ...r, enabled: on } : r)),
                      on ? `${rule.name} turned on.` : `${rule.name} turned off.`,
                    )
                  }
                />
                <Button
                  size="sm"
                  variant="ghost"
                  iconOnly
                  icon="chev-d"
                  className="ml-1.5 [&>svg]:rotate-180"
                  aria-label={`Move ${rule.name} up`}
                  disabled={i === 0}
                  onClick={() => move(i, -1)}
                />
                <Button
                  size="sm"
                  variant="ghost"
                  iconOnly
                  icon="chev-d"
                  aria-label={`Move ${rule.name} down`}
                  disabled={i === rules.length - 1}
                  onClick={() => move(i, 1)}
                />
                <Button
                  size="sm"
                  variant="ghost"
                  iconOnly
                  icon="tool"
                  aria-label={`Edit ${rule.name}`}
                  tooltip="Edit rule"
                  onClick={() => setEditing({ rule, isNew: false })}
                />
                <Button
                  size="sm"
                  variant="ghost"
                  iconOnly
                  icon="trash"
                  aria-label={`Delete ${rule.name}`}
                  onClick={() => setDeleting(rule)}
                />
              </div>
            </li>
          ))}
        </ol>
      )}

      <div className="grid items-start gap-3 sm:grid-cols-2">
        <FormField
          label="When no rule matches"
          hint="The agent a task goes to when no rule matches. The first idle writer is the default."
        >
          {(control) => (
            <select
              {...control}
              value={routing.defaultAgent ?? ""}
              onChange={(e) =>
                void onChange({ ...routing, defaultAgent: e.target.value || null }, "Default agent saved.")
              }
              className={inputClass()}
            >
              <option value="">First idle writer</option>
              {routing.defaultAgent && !writers.some((a) => a.id === routing.defaultAgent) && (
                <option value={routing.defaultAgent}>{`${routing.defaultAgent} (not in this roster)`}</option>
              )}
              {writers.map((a) => (
                <option key={a.id} value={a.id}>
                  {`${a.role} (${a.provider}, ${a.model})`}
                </option>
              ))}
            </select>
          )}
        </FormField>
      </div>

      <TestRouting workers={agents} />

      {editing && (
        <RuleEditor
          key={editing.rule.id}
          initial={editing.rule}
          isNew={editing.isNew}
          agents={agents}
          onCancel={() => setEditing(null)}
          onSave={async (rule) => {
            const next = editing.isNew ? [...rules, rule] : rules.map((r) => (r.id === rule.id ? rule : r));
            const ok = await update(next, `Rule ${rule.name} saved.`);
            if (ok) setEditing(null);
            return ok;
          }}
        />
      )}
      <ConfirmDialog
        open={deleting !== null}
        title={deleting ? `Delete rule ${deleting.name}?` : "Delete rule?"}
        tone="danger"
        confirmLabel="Delete rule"
        cancelLabel="Keep rule"
        onCancel={() => setDeleting(null)}
        onConfirm={() => {
          if (deleting)
            void update(
              rules.filter((r) => r.id !== deleting.id),
              `Rule ${deleting.name} deleted.`,
            );
          setDeleting(null);
        }}
      >
        Tasks it matched are routed by the next matching rule or the default agent. Tasks already assigned keep their
        agent.
      </ConfirmDialog>
    </div>
  );
}
