// The Roster's Chat limits view (T-144, T-160): what every chat's team may use, and what happens when
// the budget runs out. Rendered by RosterView; saves through `onChange`, and the core enforces it.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import type { SubagentSettings } from "../settings/api";
import { Answer, SectionHeader, Segmented, Toggle, inputClass } from "../ui";

/** One setting: its name and a line about it on the left, its control on the right. */
function Row({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2.5 border-t border-line px-2 py-3">
      <div className="min-w-0 flex-1 basis-64">
        <div className="text-text">{title}</div>
        <div className="text-[12px] text-text-muted">{hint}</div>
      </div>
      {children}
    </div>
  );
}

export function ChatLimits({
  value,
  onChange,
}: {
  value: SubagentSettings;
  onChange: (next: Partial<SubagentSettings>) => void;
}) {
  const { maxRunning, budgetTokens, onBudgetOut } = value;
  return (
    <>
      <Answer
        icon="check"
        tone="ok"
        title={`Up to ${maxRunning} ${maxRunning === 1 ? "member works" : "members work"} at once, sharing ${budgetTokens.toLocaleString("en-US")} tokens per chat`}
      >
        {onBudgetOut === "ask"
          ? "When the tokens run out, Central asks you."
          : "When the tokens run out, the lead finishes alone."}{" "}
        These limits apply to every team.
      </Answer>
      <section>
        <SectionHeader title="In every chat" className="mb-2" />
        <Row
          title="What members may do without asking"
          hint="Same as the chat: a chat on Auto gives its writers Auto. Reviewers and QA stay read only."
        >
          <Segmented
            size="sm"
            aria-label="What members may do without asking"
            value={value.permissions}
            onChange={(permissions) => onChange({ permissions })}
            options={[
              { value: "chat", label: "Same as the chat" },
              { value: "auto", label: "Auto" },
              { value: "acceptEdits", label: "Accept edits" },
            ]}
          />
        </Row>
        <Row title="Working at once" hint="Up to 8. Others wait their turn. Local models run one at a time.">
          <NumberField
            label="Working at once"
            value={value.maxRunning}
            min={1}
            max={8}
            step={1}
            unit="members"
            onCommit={(maxRunning) => onChange({ maxRunning })}
          />
        </Row>
        <Row
          title="Token budget"
          hint="Counts the members' tokens, not the lead's. At 90%, nobody new starts and members at work write a handoff."
        >
          <NumberField
            label="Token budget"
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
          <Segmented
            size="sm"
            aria-label="When the budget runs out"
            value={value.onBudgetOut}
            onChange={(onBudgetOut) => onChange({ onBudgetOut })}
            options={[
              { value: "ask", label: "Ask me" },
              { value: "lead", label: "The lead finishes alone" },
            ]}
          />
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
      </section>
    </>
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
