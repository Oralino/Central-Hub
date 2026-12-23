// How chats use the team (T-144), on the Roster page: the switch, the limits for every team, and
// what happens when a chat's budget runs out. Saves through `onChange`; the core enforces all of it.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import type { SubagentSettings } from "../settings/api";
import { SectionHeader, Toggle, inputClass } from "../ui";

type Change = (next: Partial<SubagentSettings>) => void;

/** One setting: its name and a line about it on the left, its control on the right. */
function Row({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-3">
      <div className="min-w-0 flex-1">
        <div className="text-[13px] text-text">{title}</div>
        <div className="text-[11px] text-text-muted">{hint}</div>
      </div>
      {children}
    </div>
  );
}

export function UseInChatsCard({ value, onChange }: { value: SubagentSettings; onChange: Change }) {
  return (
    <div className="rounded-lg border border-line bg-surface-card">
      <Row
        title="Use the team in chats"
        hint="Whichever model you chat with leads, and can hand work to these members. Off, build jobs still use the team."
      >
        <Toggle
          checked={value.enabled}
          aria-label="Use the team in chats"
          onChange={(enabled) => onChange({ enabled })}
        />
      </Row>
    </div>
  );
}

export function ChatLimitsCard({ value, onChange }: { value: SubagentSettings; onChange: Change }) {
  return (
    <section aria-label="Limits in chats" className="flex flex-col gap-2.5">
      <SectionHeader title="Limits in chats" meta="all teams" />
      <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
        <Row title="Working at once, per chat" hint="Up to 8. Others wait their turn. Local models run one at a time.">
          <NumberField
            label="Working at once, per chat"
            value={value.maxRunning}
            min={1}
            max={8}
            step={1}
            unit="members"
            onCommit={(maxRunning) => onChange({ maxRunning })}
          />
        </Row>
        <Row
          title="Token budget per chat"
          hint="Counts the members' tokens, not the lead's. At 90%, nobody new starts and members at work write a handoff."
        >
          <NumberField
            label="Token budget per chat"
            value={value.budgetTokens}
            min={10_000}
            max={5_000_000}
            step={10_000}
            unit="tokens"
            onCommit={(budgetTokens) => onChange({ budgetTokens })}
          />
        </Row>
        <Row
          title="When the budget runs out"
          hint="Nothing is lost either way: edits stay on the member's branch and the handoff is kept."
        >
          <div className="w-52 shrink-0">
            <select
              aria-label="When the budget runs out"
              value={value.onBudgetOut}
              onChange={(e) => onChange({ onBudgetOut: e.target.value as SubagentSettings["onBudgetOut"] })}
              className={inputClass()}
            >
              <option value="ask">Ask me</option>
              <option value="lead">The lead finishes alone</option>
            </select>
          </div>
        </Row>
        <Row
          title="Merge finished work automatically"
          hint="A writer works on its own branch; its changes then go into the chat's folder. Off: use Merge into chat on its card."
        >
          <Toggle
            checked={value.autoMerge}
            aria-label="Merge finished work automatically"
            onChange={(autoMerge) => onChange({ autoMerge })}
          />
        </Row>
      </div>
    </section>
  );
}

/**
 * A whole number kept as typed until Enter or leaving the field, then clamped and saved. Leaving the
 * page counts too: a shortcut such as Ctrl+N takes the field away without a blur.
 */
function NumberField({
  label,
  value,
  min,
  max,
  step,
  unit,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** Shown after the number. */
  unit: string;
  onCommit: (n: number) => void;
}) {
  const unitId = useId();
  const [draft, setDraft] = useState(String(value));
  useEffect(() => setDraft(String(value)), [value]);
  const commit = () => {
    const n = Number(draft);
    if (draft.trim() === "" || !Number.isFinite(n)) return setDraft(String(value));
    const next = Math.min(max, Math.max(min, Math.round(n)));
    setDraft(String(next));
    if (next !== value) onCommit(next);
  };
  // The unmount below needs the newest draft, not the one from the first render.
  const latest = useRef(commit);
  latest.current = commit;
  useEffect(() => () => latest.current(), []);
  return (
    <div className="flex shrink-0 items-center gap-2">
      <div className="w-32">
        <input
          type="number"
          aria-label={label}
          aria-describedby={unitId}
          min={min}
          max={max}
          step={step}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && commit()}
          className={`${inputClass()} tabular-nums`}
        />
      </div>
      <span id={unitId} className="w-14 text-[12px] text-text-muted">
        {unit}
      </span>
    </div>
  );
}
