import { Button } from "../ui";

/** The Activity switch (list icon) at the end of the chat header (T-077). */
export function ActivitySwitch({ on, onClick }: { on: boolean; onClick: () => void }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      iconOnly
      icon="list"
      aria-label="Activity panel"
      title="Activity panel"
      aria-pressed={on}
      className="aria-pressed:bg-surface-raised aria-pressed:text-text"
      onClick={onClick}
    />
  );
}

/** The side panel switch (panel icon). */
export function SideSwitch({ on, onClick }: { on: boolean; onClick: () => void }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      iconOnly
      icon="panel"
      aria-label="Side panel"
      title="Show or hide the side panel"
      aria-pressed={on}
      className="aria-pressed:bg-surface-raised aria-pressed:text-text"
      onClick={onClick}
    />
  );
}
