// Two small controls of the open chat (T-207): how much of the agent's work it shows, and the way back to
// its newest message. Used by ChatView.
import { setWorkView, useWorkView } from "../../chats/workView";
import { Button, Segmented } from "../../ui";

/** "Messages", "Steps" or "Everything", for every chat. */
export function WorkViewSwitch() {
  return (
    <Segmented
      size="sm"
      aria-label="How much of the agent's work to show"
      value={useWorkView()}
      onChange={setWorkView}
      options={[
        { value: "messages", label: "Messages" },
        { value: "steps", label: "Steps" },
        { value: "all", label: "Everything" },
      ]}
    />
  );
}

/** Floats over the end of the transcript while the owner reads further up; it takes no room of its own.
 * `bottom`: pixels the changed-files bar covers there. */
export function JumpToLatest({ bottom, onClick }: { bottom: number; onClick: () => void }) {
  return (
    <div className="sticky z-10 flex h-0 items-end justify-center" style={{ bottom }}>
      <Button size="sm" icon="chev-d" className="shadow-overlay" onClick={onClick}>
        Jump to latest
      </Button>
    </div>
  );
}
