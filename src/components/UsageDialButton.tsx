import { TOP_ROW } from "./composer/fitRow";
import { formatResetTime } from "../lib/format";
import type { ProviderQuota, QuotaPool } from "../usage/api";
import { Button, Menu, Meter, MenuItem, MenuSeparator, UsageDial } from "../ui";

// The usage chip next to the model button (T-089, mockup option D): "5h 32% · wk 19%", the share of
// each limit used, amber from 70 and red from 90. Press it for each limit with a bar and when it
// resets, in words.

export const OPEN_VIEW_EVENT = "hub:open-view";
/** Asks App to show a view ("usage"). */
export const openView = (view: string) =>
  window.dispatchEvent(new CustomEvent<string>(OPEN_VIEW_EVENT, { detail: view }));

/** The Claude Code plan's pool: the limits a Claude Code chat runs on. */
export function claudePool(quotas: ProviderQuota[]): QuotaPool | null {
  const q = quotas.find(
    (p) => p.status === "available" && (p.provider === "claude_code" || p.provider === "claudeCode"),
  );
  return q?.pools[0] ?? null;
}

const used = (remaining: number | null) => (remaining === null ? null : Math.min(100, Math.max(0, 100 - remaining)));

/** The dial and its window, from the quotas the chat already reads after each reply. */
export function UsageDialButton({ quotas }: { quotas: ProviderQuota[] }) {
  const pool = claudePool(quotas);
  const five = pool ? used(pool.fiveHourRemainingPct) : null;
  const week = pool ? used(pool.weeklyRemainingPct) : null;
  if (!pool || (five === null && week === null)) return null;
  const words = [
    five !== null && `5-hour limit ${Math.round(five)}% used`,
    week !== null && `weekly limit ${Math.round(week)}% used`,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <Menu
      label="Plan usage"
      placement="top-end"
      width={300}
      trigger={(trigger) => (
        <Button
          {...trigger}
          variant="ghost"
          size="sm"
          aria-label={`Plan usage: ${words}`}
          tooltip={`Plan usage: ${words}`}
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
              <Share label="wk" pct={week} />
            </span>
          )}
        </Button>
      )}
    >
      <p className="px-2 pt-1.5 pb-1 text-[12px] font-medium text-text">Plan usage</p>
      {five !== null && <Limit title="5-hour limit" usedPct={five} resets={pool.fiveHourResets} />}
      {week !== null && <Limit title="Weekly limit" usedPct={week} resets={pool.weeklyResets} />}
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
