// One provider row in the API providers list (T-193): logo, name, live status dot with words,
// switch (for added providers) or "Add key" / "Connect" button (for unadded ones), and chevron.
// Rendered by ApiProvidersView; clicking selects the row to open ProviderDetails.
import type { CatalogProvider, EntryView } from "./api";
import { entryStatusText, providerStateStatus } from "./display";
import { Button, ProviderMark, SelectRow, StatusDot, Toggle } from "../ui";

/** Row for an already-connected provider: logo, name, state with words, on/off switch and chevron. */
export function AddedProviderRow({
  entry,
  selected,
  busy,
  onSelect,
  onToggle,
}: {
  entry: EntryView;
  selected: boolean;
  busy?: boolean;
  onSelect: () => void;
  onToggle: (enabled: boolean) => void;
}) {
  const text = entryStatusText(entry);
  const dot = providerStateStatus(entry.enabled ? entry.state : "off");
  return (
    <SelectRow
      itemId={entry.id}
      selected={selected}
      onSelect={onSelect}
      label={`${entry.name}, ${text}`}
      trailing={
        <Toggle
          checked={entry.enabled}
          busy={busy}
          onChange={onToggle}
          aria-label={`Turn ${entry.name} ${entry.enabled ? "off" : "on"}`}
        />
      }
    >
      <span className="flex min-w-0 items-center gap-3">
        <span className={entry.enabled ? "flex" : "flex opacity-50"}>
          <ProviderMark provider={entry.id} name={entry.name} />
        </span>
        <span className="flex min-w-0 flex-1 flex-col @xl:flex-row @xl:items-center @xl:gap-3">
          <span
            className={`truncate font-medium @xl:w-40 @xl:shrink-0 ${entry.enabled ? "text-text" : "text-text-muted"}`}
          >
            {entry.name}
          </span>
          <span className="min-w-0 flex-1 truncate">
            <StatusDot status={dot} label={text} />
          </span>
        </span>
      </span>
    </SelectRow>
  );
}

/** Row for an unadded catalog provider: logo, name, and "Add key" (or "Connect" when keyless). */
export function CatalogProviderRow({
  provider,
  selected,
  onSelect,
}: {
  provider: CatalogProvider;
  selected: boolean;
  onSelect: () => void;
}) {
  const action = provider.keyless ? "Connect" : "Add key";
  return (
    <SelectRow
      itemId={provider.id}
      selected={selected}
      onSelect={onSelect}
      label={`${provider.name}, ${action}`}
      trailing={
        <Button size="sm" onClick={onSelect}>
          {action}
        </Button>
      }
    >
      <span className="flex min-w-0 items-center gap-3">
        <ProviderMark provider={provider.id} name={provider.name} />
        <span className="min-w-0 flex-1 truncate text-text">{provider.name}</span>
      </span>
    </SelectRow>
  );
}
