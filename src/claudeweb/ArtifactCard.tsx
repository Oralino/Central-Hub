// One artifact as a card (T-088): thumbnail or an icon tile, title, description, creator and
// counts. Used by ExploreView's sections and by its search results. The thumbnail is a public
// image on claudeusercontent.com, loaded lazily and without a referrer.
import { Icon } from "../ui";
import type { ExplorePick } from "./api";

const compact = (n: number) =>
  n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n);

export default function ArtifactCard({
  pick,
  selected,
  onOpen,
}: {
  pick: ExplorePick;
  selected: boolean;
  onOpen: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-pressed={selected}
      className={`flex min-h-[200px] flex-col gap-2 overflow-hidden rounded-lg border p-2.5 text-left transition-colors duration-[120ms] ${
        selected
          ? "border-line-strong bg-surface-raised"
          : "border-line bg-surface-card hover:border-line-strong hover:bg-surface-raised"
      }`}
    >
      {pick.thumb ? (
        <img
          src={pick.thumb}
          alt=""
          loading="lazy"
          referrerPolicy="no-referrer"
          className="h-[104px] w-full rounded-md bg-surface-sunk object-cover"
        />
      ) : (
        <span className="flex h-[104px] w-full items-center justify-center rounded-md bg-surface-sunk text-text-muted">
          <Icon name="layers" size={20} />
        </span>
      )}
      <span className="truncate text-[13px] font-medium text-text">{pick.title}</span>
      <span className="line-clamp-2 min-h-[34px] flex-1 text-[12px] leading-[17px] text-text-tertiary">
        {pick.description}
      </span>
      <span className="flex min-w-0 flex-wrap gap-x-2.5 font-mono text-[11px] whitespace-nowrap text-text-muted tabular-nums">
        {pick.creator && <span className="w-full truncate">@{pick.creator}</span>}
        {pick.views > 0 && <span className="shrink-0">{compact(pick.views)} views</span>}
        {pick.copies > 0 && <span className="shrink-0">{compact(pick.copies)} copies</span>}
      </span>
    </button>
  );
}
