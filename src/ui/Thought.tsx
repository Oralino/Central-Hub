// Thought (COMPONENTS.md "Thought", T-062): the model's reasoning in a chat. While it streams, a
// "Thinking…" row with its newest lines under it; once the reply moves on, one "Thought for 12s"
// row, closed, that opens in place to the whole text. Muted and set off by a rule, so it never
// reads as the reply.
import { useId, useState } from "react";
import { Icon } from "./icons";
import { formatElapsed } from "../lib/format";

export function Thought({ text, seconds, live = false }: { text: string; seconds?: number | null; live?: boolean }) {
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const shown = live || open;
  const label = live ? "Thinking…" : seconds ? `Thought for ${formatElapsed(seconds)}` : "Thought";
  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        disabled={live}
        aria-expanded={shown}
        aria-controls={bodyId}
        className="flex w-fit items-center gap-2 rounded-xs text-[12px] text-text-tertiary transition-colors duration-[120ms] hover:text-text-secondary disabled:hover:text-text-tertiary"
      >
        <Icon name="sparkle" size={12} />
        <span>{label}</span>
        {!live && (
          <Icon
            name="chev-r"
            size={12}
            className={`transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
          />
        )}
      </button>
      <div
        id={bodyId}
        hidden={!shown}
        // Live, only the newest lines show: the column is reversed so it stays pinned to the end.
        className={`border-l border-line-strong pl-3 text-[13px] leading-relaxed whitespace-pre-wrap text-text-muted ${
          live ? "flex max-h-16 flex-col-reverse overflow-hidden" : ""
        }`}
      >
        {shown && <div>{text.trim()}</div>}
      </div>
    </div>
  );
}
