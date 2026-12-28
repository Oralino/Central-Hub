// "Left today" on the Quota tab (T-195): the tokens left with all providers together, one bar split
// by limit and a row per limit. The numbers come from src-tauri/src/routing/quota/budget.rs.
import { useState } from "react";
import { Button, Card, ProviderMark, Segmented } from "../ui";
import type { QuotaBudget as Budget, QuotaBudgetRow } from "./api";
import {
  budgetFullMonth,
  budgetNote,
  budgetRowName,
  budgetRowText,
  budgetTotal,
  formatQuotaTokens,
  unknownText,
  type BudgetPeriod,
} from "./display";

/** One chart colour per provider, in the order they come. */
const COLOURS = ["bg-chart-1", "bg-chart-3", "bg-chart-6", "bg-chart-2", "bg-chart-5", "bg-chart-4"];
/** Rows shown before "Show all". */
const FIRST_ROWS = 8;

const rowKey = (r: QuotaBudgetRow) =>
  `${r.entryId}:${typeof r.covers === "string" ? r.covers : `model:${r.covers.model}`}`;

export function QuotaBudget({ budget, now }: { budget: Budget; now: number }) {
  const [period, setPeriod] = useState<BudgetPeriod>("today");
  const [showAll, setShowAll] = useState(false);
  if (budget.rows.length === 0) return null;

  const providers = [...new Set(budget.rows.map((r) => r.entryId))];
  const colour = (id: string) => COLOURS[providers.indexOf(id) % COLOURS.length];
  const total = budgetTotal(budget.rows, period);
  const shown = showAll ? budget.rows : budget.rows.slice(0, FIRST_ROWS);
  const hidden = budget.rows.length - shown.length;
  const note = budgetNote(budget);

  return (
    <Card className="flex flex-col gap-3 p-4">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <h3 className="text-sm font-medium text-text">{period === "today" ? "Left today" : "Left this month"}</h3>
        <Segmented
          size="sm"
          aria-label="Period of the tokens left"
          value={period}
          onChange={setPeriod}
          options={[
            { value: "today", label: "Today" },
            { value: "month", label: "This month" },
          ]}
        />
      </div>

      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 text-xs text-text-muted tabular-nums">
        <p>
          <span className="text-sm font-medium text-text">{total.lead}</span>, {total.rest}
        </p>
        <p>
          A full month gives about{" "}
          <span className="text-sm font-medium text-text">{budgetFullMonth(budget.rows)} tokens</span>
        </p>
      </div>

      <div className="flex h-2.5 gap-0.5" role="img" aria-label={`${total.lead}, ${total.rest}`}>
        {budget.rows.map((r) => {
          const { used, left } = r[period];
          const all = used + left;
          if (all === 0) return null;
          return (
            <span
              key={rowKey(r)}
              title={`${budgetRowName(r)}, ${r.entryName}: ${formatQuotaTokens(left)} left`}
              className="flex min-w-0.5 overflow-hidden rounded-sm bg-line-strong"
              style={{ flexGrow: all, flexBasis: 0 }}
            >
              <span className={colour(r.entryId)} style={{ width: `${(100 * left) / all}%` }} />
            </span>
          );
        })}
      </div>

      <ul className="grid grid-cols-1 gap-x-9 gap-y-2 @5xl:grid-cols-2">
        {shown.map((r) => {
          const t = budgetRowText(r, period, now);
          return (
            <li key={rowKey(r)} className="flex min-w-0 items-center gap-2 text-xs">
              <span aria-hidden="true" className={`size-2 shrink-0 rounded-full ${colour(r.entryId)}`} />
              <ProviderMark provider={r.entryId} name={r.entryName} size="sm" />
              <span
                className={`min-w-0 flex-1 truncate text-text ${typeof r.covers === "string" ? "" : "font-mono"}`}
                title={`${budgetRowName(r)}, ${r.entryName}`}
              >
                {budgetRowName(r).split("/").pop()}
              </span>
              {t.usedUp ? (
                <span className="shrink-0 text-danger">{t.usedUp}</span>
              ) : (
                <span className="shrink-0 font-mono text-text-secondary tabular-nums">{t.left}</span>
              )}
              {t.requests && <span className="shrink-0 text-text-muted tabular-nums">{t.requests}</span>}
            </li>
          );
        })}
      </ul>

      {(hidden > 0 || showAll) && budget.rows.length > FIRST_ROWS && (
        <div>
          <Button variant="ghost" size="sm" aria-expanded={showAll} onClick={() => setShowAll((v) => !v)}>
            {showAll ? "Show fewer" : `Show all ${budget.rows.length}`}
          </Button>
        </div>
      )}
      {budget.unknownBy.length > 0 && (
        <ul className="flex flex-col gap-1">
          {budget.unknownBy.map((u) => (
            <li key={u.entryId} className="flex min-w-0 items-center gap-2 text-xs text-text-secondary">
              <ProviderMark provider={u.entryId} name={u.entryName} size="sm" />
              {unknownText(u)}
            </li>
          ))}
        </ul>
      )}
      {note && <p className="text-xs text-text-muted">{note}</p>}
    </Card>
  );
}
