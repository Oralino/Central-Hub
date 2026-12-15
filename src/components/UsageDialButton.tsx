import { TOP_ROW } from "./composer/fitRow";
import { formatResetTime } from "../lib/format";
import type { ChatTool, LocalSourceId } from "../chats/api";
import { poolForTarget } from "../chats/quotaHelper";
import { longWindowName, type ProviderQuota } from "../usage/api";
import { Button, Menu, Meter, MenuItem, MenuSeparator, UsageDial } from "../ui";

// The usage chip next to the model button (T-089, mockup option D): "5h 32% · wk 19%", the share of
// each limit used, amber from 70 and red from 90. Press it for each limit with a bar and when it
// resets, in words.

export const OPEN_VIEW_EVENT = "hub:open-view";
/** Asks App to show a view ("usage"). */
export const openView = (view: string) =>
  window.dispatchEvent(new CustomEvent<string>(OPEN_VIEW_EVENT, { detail: view }));

const used = (remaining: number | null) => (remaining === null ? null : Math.min(100, Math.max(0, 100 - remaining)));

/**
 * The dial and its window for the model now picked (poolForTarget in chats/quotaHelper.ts): Claude Code's
 * plan, Codex's plan, Antigravity's Gemini pool or its Claude / GPT pool. Local and API models have no plan, so the
 * chip is hidden. Reads the quotas the chat already fetches after each reply.
 */
export function UsageDialButton({
  quotas,
  tool,
  model,
  source,
}: {
  quotas: ProviderQuota[];
  tool: ChatTool;
  model: string;
  source: LocalSourceId | null;
}) {
  const hit = poolForTarget(quotas, tool, model, source);
  const pool = hit?.pool ?? null;
  const poolName = hit?.poolName ?? "Plan";
  const five = pool ? used(pool.fiveHourRemainingPct) : null;
  const week = pool ? used(pool.weeklyRemainingPct) : null;
  if (!pool || (five === null && week === null)) return null;
  const words = [
    five !== null && `5-hour limit ${Math.round(five)}% used`,
    week !== null && `${longWindowName(pool)} limit ${Math.round(week)}% used`,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <Menu
      label={`${poolName} usage`}
      placement="top-end"
      width={300}
      trigger={(trigger) => (
        <Button
          {...trigger}
          variant="ghost"
          size="sm"
          aria-label={`${poolName} usage: ${words}`}
          tooltip={`${poolName} usage: ${words}`}
          className="gap-1.5 font-mono tabular-nums"
        >
          {/* In the chat box's top row (composer/fitRow.ts) the weekly share goes first, then the
              words, and the dial alone is what is left. */}
          <UsageDial fiveHourUsedPct={five} weeklyUsedPct={week} label={words} size={16} />
          {five !== null && (
            <span className="inline-flex" data-fit-hide={TOP_ROW.usageText}>
              <Share label="5h" pct={five} />
            </span>
          )}
          {week !== null && (
            <span
              className="inline-flex items-baseline gap-1.5"
              data-fit-hide={five !== null ? TOP_ROW.usageWeek : TOP_ROW.usageText}
            >
              {five !== null && <span className="text-text-muted">·</span>}
              <Share label={longWindowName(pool) === "monthly" ? "mo" : "wk"} pct={week} />
            </span>
          )}
        </Button>
      )}
    >
      <p className="px-2 pt-1.5 pb-1 text-[12px] font-medium text-text">{poolName} usage</p>
      {five !== null && <Limit title="5-hour limit" usedPct={five} resets={pool.fiveHourResets} />}
      {week !== null && (
        <Limit
          title={longWindowName(pool) === "monthly" ? "Monthly limit" : "Weekly limit"}
          usedPct={week}
          resets={pool.weeklyResets}
        />
      )}
      <MenuSeparator />
      <MenuItem icon="usage" onSelect={() => openView("usage")}>
        Open Usage page
      </MenuItem>
    </Menu>
  );
}

function Limit({ title, usedPct, resets }: { title: string; usedPct: number; resets: string | null }) {
  const resetText = formatResetTime(resets);
  return (
    <div className="flex flex-col gap-1 px-2 py-1.5">
      <Meter
        value={usedPct}
        max={100}
        label={title}
        warnAt={70}
        dangerAt={90}
        format={(v) => `${Math.round(v)}% used`}
      />
      {resetText && <p className="text-[12px] text-text-muted">{resetText}</p>}
    </div>
  );
}

/** One limit in the chip: its name in muted type, the share used coloured by how close it is. */
function Share({ label, pct }: { label: string; pct: number }) {
  const tone = pct >= 90 ? "text-danger" : pct >= 70 ? "text-warning" : "text-text";
  return (
    <span className="inline-flex items-baseline gap-1 text-[13px]">
      <span className="text-text-muted">{label}</span>
      <span className={tone}>{`${Math.round(pct)}%`}</span>
    </span>
  );
}
