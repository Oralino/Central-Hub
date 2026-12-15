import { Fragment, useId, useState, type ReactNode } from "react";
import type { ChatRef } from "../chats/api";
import { StatTile } from "../ui";
import { useChangesTile } from "./ChatChangesSection";
import { useOutputsTile } from "./ChatOutputsSection";
import { useStepsTile } from "./ChatStepsSection";

/** One tile of the work row: its number, the line under it and the detail it opens. */
export interface WorkTile {
  key: string;
  label: string;
  value: ReactNode;
  sub: ReactNode;
  body: ReactNode;
  /** A dialog the detail opens ("Show all"); kept mounted outside the detail so closing the
   * tile does not leave it half open. */
  dialog?: ReactNode;
}

const OPEN_KEY = "hub.panel.workTile";

function readOpen(): string | null {
  try {
    return localStorage.getItem(OPEN_KEY);
  } catch {
    return null;
  }
}

/**
 * What the chat produced and did (T-122): Changes, Steps and Outputs as three tiles under the
 * Context, read at a glance. Pressing a tile opens its detail right below the row; pressing it
 * again closes it. Which tile is open is remembered for every chat.
 */
export function ChatWorkTiles({ chat }: { chat: ChatRef }) {
  const tiles = [useChangesTile(chat), useStepsTile(chat), useOutputsTile(chat)];
  const [openKey, setOpenKey] = useState<string | null>(readOpen);
  const detailId = useId();
  const open = tiles.find((t) => t.key === openKey) ?? null;
  const press = (key: string) => {
    const next = openKey === key ? null : key;
    setOpenKey(next);
    try {
      if (next) localStorage.setItem(OPEN_KEY, next);
      else localStorage.removeItem(OPEN_KEY);
    } catch {
      // Storage can be unavailable; the tiles still work for this session.
    }
  };
  return (
    <section aria-label="Work" className="flex flex-col gap-3">
      <div className="grid grid-cols-3 gap-2">
        {tiles.map((t) => (
          <StatTile
            key={t.key}
            label={t.label}
            value={t.value}
            sub={t.sub}
            pressed={t.key === openKey}
            controls={detailId}
            onClick={() => press(t.key)}
          />
        ))}
      </div>
      {open && (
        <div
          id={detailId}
          aria-label={open.label}
          role="region"
          className="flex flex-col gap-2 border-l border-line-strong pl-3 text-[12px] text-text-secondary"
        >
          {open.body}
        </div>
      )}
      {tiles.map((t) => t.dialog && <Fragment key={t.key}>{t.dialog}</Fragment>)}
    </section>
  );
}
