// The answer at the top of the Extensions tab (T-159): files the scan couldn't read, otherwise how many
// extensions are on, with the ones that are off as links to their rows. Rendered by ExtensionsView.
import type { Extension, Inventory } from "./api";
import { byName, TOOL_LABEL } from "./list";
import { Button, Icon } from "../ui";

/** Names listed before the rest is behind "and 4 more". */
const NAMES = 3;

export default function Verdict({
  inv,
  tucked,
  onReveal,
  onOffOnly,
}: {
  inv: Inventory;
  /** Ids of items that came with a plugin: the plugin's name stands for them. */
  tucked: ReadonlySet<string>;
  onReveal: (e: Extension) => void;
  onOffOnly: () => void;
}) {
  const total = inv.extensions.length;
  const on = inv.extensions.filter((e) => e.enabled).length;
  const off = inv.extensions.filter((e) => !e.enabled && !tucked.has(e.id)).sort(byName);
  // Off along with their plugin, so the names add up to the count in the title.
  const inside = total - on - off.length;
  const missing = inv.tools.filter((t) => !t.installed).map((t) => TOOL_LABEL[t.tool]);
  const skipped = inv.warnings.length;
  const count = on === total ? `All ${total} extensions are on` : `${on} of ${total} extensions are on`;
  const title =
    skipped === 0 ? count : skipped === 1 ? "A file could not be read" : `${skipped} files could not be read`;
  const link = (label: string, onClick: () => void) => (
    <Button variant="ghost" size="sm" className="-mx-1" onClick={onClick}>
      {label}
    </Button>
  );

  return (
    <div className="flex items-start gap-3">
      <Icon
        name={skipped ? "alert" : "check"}
        size={20}
        className={`mt-1 shrink-0 ${skipped ? "text-warning" : "text-success"}`}
      />
      <div className="min-w-0 flex-1">
        <p className="text-[20px] leading-snug tracking-tight text-text" aria-live="polite">
          {title}
        </p>
        <div className="text-[12px] text-text-secondary">
          {inv.warnings.map((w, i) => (
            <p key={i} className="wrap-anywhere">
              {w}
            </p>
          ))}
          {skipped > 0 && <p>What it sets up is missing below. {count}.</p>}
          <div className="flex flex-wrap items-center gap-x-1.5">
            {off.length > 0 && (
              <>
                <span>Turned off:</span>
                {off.slice(0, NAMES).map((e) => (
                  <span key={e.id}>{link(e.name, () => onReveal(e))}</span>
                ))}
                {off.length > NAMES && link(`and ${off.length - NAMES} more`, onOffOnly)}
                {inside > 0 && (
                  <span className="text-text-muted">
                    with {inside} {inside === 1 ? "item" : "items"} inside
                  </span>
                )}
              </>
            )}
            {missing.length > 0 && (
              <span className="text-text-muted">
                {missing.join(" and ")} {missing.length > 1 ? "are" : "is"} not installed.
              </span>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
