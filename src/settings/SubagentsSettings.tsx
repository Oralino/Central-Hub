// Settings > Subagents (T-130): the master switch, a per-model Off / Read only / Read and write table,
// the limits, and the three fixed rules (each tool's own agents: T-139, `subagents/own_agents.rs`). Mounted by
// SettingsView; `onChange` saves through its normal path.
// Central enforces all of it, so a model set to Off is hidden from the main agent entirely.
import { useEffect, useState } from "react";
import { quotaForTarget, type TargetQuotaInfo } from "../chats/quotaHelper";
import { ProviderDot } from "../components/SubagentParts";
import { formatResetTime } from "../lib/format";
import { SectionHeader, Segmented, Toggle } from "../ui";
import type { ProviderQuota } from "../usage/api";
import { api as usageApi } from "../usage/client";
import { api } from "./client";
import type { SubagentAccess, SubagentModel, SubagentSettings } from "./api";

const ACCESS_OPTIONS: { value: SubagentAccess; label: string }[] = [
  { value: "off", label: "Off" },
  { value: "read", label: "Read only" },
  { value: "write", label: "Read and write" },
];

const MIN_RUNNING = 1;
const MAX_RUNNING = 8;
const MIN_BUDGET = 10_000;
const MAX_BUDGET = 5_000_000;
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, Math.round(n)));

const GROUP_ORDER: SubagentModel["group"][] = ["Claude Code", "Antigravity", "Codex", "Local", "Paid API"];

/** Maps a subagent catalog entry to its live provider quota pool, if it draws from a plan quota. */
function quotaForModel(quotas: ProviderQuota[], m: SubagentModel): TargetQuotaInfo | null {
  if (m.key.startsWith("claude:")) return quotaForTarget(quotas, "claudeCode", m.key.slice(7), null);
  if (m.key.startsWith("codex:")) return quotaForTarget(quotas, "codex", m.key.slice(6), null);
  if (m.key.startsWith("agy:")) return quotaForTarget(quotas, "antigravity", m.key.slice(4), null);
  return null;
}

const inputCls =
  "h-8 w-28 rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text tabular-nums";

export function SubagentsSettings({
  value,
  onChange,
}: {
  value: SubagentSettings;
  onChange: (next: SubagentSettings) => void;
}) {
  const [models, setModels] = useState<SubagentModel[] | null>(null);
  const [quotas, setQuotas] = useState<ProviderQuota[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [runningDraft, setRunningDraft] = useState(String(value.maxRunning));
  const [budgetDraft, setBudgetDraft] = useState(String(value.budgetTokens));

  useEffect(() => {
    let alive = true;
    api
      .listSubagentModels()
      .then((m) => alive && setModels(m))
      .catch(() => alive && setLoadError("Couldn't list the models. Close Settings and try again."));
    usageApi
      .getProviderQuotas()
      .then((q) => alive && setQuotas(q))
      .catch(() => {});
    return () => void (alive = false);
  }, []);
  // A save can come back with other numbers (clamped by the core): show them.
  useEffect(() => setRunningDraft(String(value.maxRunning)), [value.maxRunning]);
  useEffect(() => setBudgetDraft(String(value.budgetTokens)), [value.budgetTokens]);

  const commitRunning = () => {
    const n = Number(runningDraft);
    if (!Number.isFinite(n) || runningDraft.trim() === "") return setRunningDraft(String(value.maxRunning));
    const next = clamp(n, MIN_RUNNING, MAX_RUNNING);
    setRunningDraft(String(next));
    if (next !== value.maxRunning) onChange({ ...value, maxRunning: next });
  };
  const commitBudget = () => {
    const n = Number(budgetDraft);
    if (!Number.isFinite(n) || budgetDraft.trim() === "") return setBudgetDraft(String(value.budgetTokens));
    const next = clamp(n, MIN_BUDGET, MAX_BUDGET);
    setBudgetDraft(String(next));
    if (next !== value.budgetTokens) onChange({ ...value, budgetTokens: next });
  };

  const groups = GROUP_ORDER.map((g) => ({ group: g, rows: (models ?? []).filter((m) => m.group === g) })).filter(
    (g) => g.rows.length > 0,
  );

  return (
    <section className="space-y-2.5">
      <div>
        <SectionHeader title="Subagents" />
        <p className="mt-1.5 text-[11px] text-text-muted">
          Let a chat's main agent ask other models for help, such as a second opinion from Gemini. Central runs them and
          enforces every limit here.
        </p>
      </div>

      <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Let chats start subagents on other models</div>
            <div className="text-[11px] text-text-muted">Adds the hub agents tools to every chat's agent.</div>
          </div>
          <Toggle
            checked={value.enabled}
            aria-label="Let chats start subagents on other models"
            onChange={(enabled) => onChange({ ...value, enabled })}
          />
        </div>

        <div className="p-3.5">
          <div className="text-[13px] text-text">Models the main agent may use as subagents</div>
          <div className="text-[11px] text-text-muted">
            Off hides the model from the agent. Read only allows reviewer and QA work. Read and write also allows coder
            and writer work, which edits files. Models with 0% quota left are skipped automatically. Paid API models
            start Off.
          </div>
        </div>

        <div className={value.enabled ? "" : "opacity-60"}>
          {models === null && !loadError && <p className="p-3.5 text-[12px] text-text-muted">Loading models…</p>}
          {loadError && <p className="p-3.5 text-[12px] text-danger">{loadError}</p>}
          {groups.map(({ group, rows }) => (
            <div key={group} role="group" aria-label={group} className="border-t border-line first:border-t-0">
              <div className="bg-surface-sunk px-3.5 py-1.5 text-[11px] font-medium text-text-secondary">
                {group === "Paid API" ? "Paid API (off until you turn them on)" : group}
              </div>
              <ul className="divide-y divide-line">
                {rows.map((m) => {
                  const access = value.models[m.key] ?? m.defaultAccess;
                  const quota = m.unavailable ? null : quotaForModel(quotas, m);
                  const remaining = quota ? quota.remainingPct : null;
                  const pctLabel =
                    remaining === null ? null : remaining > 0 && remaining < 1 ? "<1%" : `${Math.round(remaining)}%`;
                  const quotaTone =
                    remaining === null
                      ? "text-text-muted"
                      : remaining <= 0
                        ? "text-danger"
                        : remaining <= 20
                          ? "text-warning"
                          : "text-text-muted";
                  const resetText = quota ? formatResetTime(quota.resetsAt) : null;
                  const quotaText =
                    quota && remaining !== null && pctLabel !== null
                      ? remaining <= 0
                        ? `Out of quota${resetText ? ` · ${resetText}` : ""}`
                        : remaining <= 20
                          ? `${pctLabel} ${quota.windowLabel} left${resetText ? ` · ${resetText}` : ""}`
                          : `${pctLabel} left`
                      : null;
                  return (
                    <li key={m.key} className="flex flex-wrap items-center gap-x-4 gap-y-1.5 px-3.5 py-2.5">
                      <div className="flex min-w-0 flex-1 basis-48 flex-col">
                        <span className="flex items-center gap-2 text-[13px] text-text">
                          <ProviderDot provider={m.provider} />
                          <span className="min-w-0 truncate" title={m.label}>
                            {m.label}
                          </span>
                        </span>
                        <span className="pl-4 text-[11px] text-text-muted tabular-nums">
                          {m.unavailable ?? m.paysFrom}
                          {quotaText && <span className={quotaTone}> · {quotaText}</span>}
                        </span>
                      </div>
                      <fieldset disabled={!!m.unavailable} className={`min-w-0 ${m.unavailable ? "opacity-50" : ""}`}>
                        <Segmented
                          size="sm"
                          aria-label={`Access for ${m.label}`}
                          optionSuffix={m.label}
                          options={ACCESS_OPTIONS}
                          value={m.unavailable ? "off" : access}
                          onChange={(next) => onChange({ ...value, models: { ...value.models, [m.key]: next } })}
                        />
                      </fieldset>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <label htmlFor="subagentsMaxRunning" className="text-[13px] text-text">
              Running at once, per chat
            </label>
            <div className="text-[11px] text-text-muted">
              Up to 8. Further calls wait their turn. Local models run one at a time.
            </div>
          </div>
          <input
            id="subagentsMaxRunning"
            type="number"
            min={MIN_RUNNING}
            max={MAX_RUNNING}
            step={1}
            value={runningDraft}
            onChange={(e) => setRunningDraft(e.target.value)}
            onBlur={commitRunning}
            onKeyDown={(e) => e.key === "Enter" && commitRunning()}
            className={inputCls}
          />
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <label htmlFor="subagentsBudget" className="text-[13px] text-text">
              Token budget per chat
            </label>
            <div className="text-[11px] text-text-muted">
              Tracked across replies in a chat. When used up, subagents stop with a handoff; click Reset with handoff in
              the Context card for a fresh context and budget.
            </div>
          </div>
          <input
            id="subagentsBudget"
            type="number"
            min={MIN_BUDGET}
            max={MAX_BUDGET}
            step={10_000}
            value={budgetDraft}
            onChange={(e) => setBudgetDraft(e.target.value)}
            onBlur={commitBudget}
            onKeyDown={(e) => e.key === "Enter" && commitBudget()}
            className={inputCls}
          />
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Each tool's own agents</div>
            <div className="text-[11px] text-text-muted">
              Off while subagents are on, so every subagent follows the models above. Only their helpers for searching
              code and reading web pages still start, on the tool's own models: Explore and web-fetch in Claude Code
              (web-fetch uses Haiku), explorer in Codex (GPT-6 models have none and search themselves), research in
              Antigravity.
            </div>
          </div>
          <span className="shrink-0 text-[11px] text-text-muted">Fixed</span>
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Subagents start their own subagents</div>
            <div className="text-[11px] text-text-muted">
              Never. Subagents don't get these tools, so models can't loop.
            </div>
          </div>
          <span className="shrink-0 text-[11px] text-text-muted">Fixed</span>
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Where writers work</div>
            <div className="text-[11px] text-text-muted">
              In git repositories, every writer gets its own isolated worktree and branch so a failed run never leaves
              partial edits in your chat's folder. If one stops partway, another model can continue its worktree from
              its handoff. Reviewers and QA always read the chat's folder. Chats in Plan mode can't start writers.
            </div>
          </div>
          <span className="shrink-0 text-[11px] text-text-muted">Fixed</span>
        </div>

        <div className="flex items-center justify-between gap-4 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Merge finished writers automatically</div>
            <div className="text-[11px] text-text-muted">
              When a writer finishes in its own worktree, its changes go into the chat's folder as uncommitted changes
              once no other merge is running; the combined folder still needs a fresh check. Failed writers never merge.
              Off: use "Merge into chat" on its card.
            </div>
          </div>
          <Toggle
            checked={value.autoMerge}
            aria-label="Merge finished writers automatically"
            onChange={(autoMerge) => onChange({ ...value, autoMerge })}
          />
        </div>
      </div>
    </section>
  );
}
