// "Start chat in Central Hub" for an Explore artifact (T-088). Asks what the owner wants to do,
// whether to include the artifact's code (public artifacts only, fetched and trimmed by the
// core) and whether to run in "Ask every time" mode, then hands a prepared first message to the
// new-chat screen through `onStart`. Opened from ExploreView's detail panel.
import { useState } from "react";
import { Button, Callout, Checkbox, Dialog, Segmented } from "../ui";
import { claudeWebApi as api, type ExplorePick } from "./api";
import { explorePrompt, type Goal } from "./prompts";
import type { ChatSeed } from "./seed";

export default function StartChatDialog({
  pick,
  onClose,
  onStart,
}: {
  pick: ExplorePick;
  onClose: () => void;
  onStart: (seed: Omit<ChatSeed, "n">) => void;
}) {
  const [goal, setGoal] = useState<Goal>("make");
  const [withCode, setWithCode] = useState(true);
  const [ask, setAsk] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const start = async (code: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const src = code ? await api.artifactSource(pick.id, pick.ver) : null;
      onStart({ text: explorePrompt(pick, goal, src?.html ?? null), mode: ask ? "ask" : null });
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onClose={onClose}
      closeDisabled={busy}
      title={`Start a chat from "${pick.title}"`}
      description="The hub opens a new chat with a first message ready. You pick the model and folder there, and can edit the message before sending."
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          {error && (
            <Button onClick={() => void start(false)} disabled={busy}>
              Start without the code
            </Button>
          )}
          <Button variant="primary" icon="chat" busy={busy} onClick={() => void start(withCode)}>
            Start chat
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Segmented
          aria-label="What you want to do"
          value={goal}
          onChange={setGoal}
          options={[
            { value: "make", label: "Make my own version" },
            { value: "learn", label: "Learn how it works" },
          ]}
        />
        <Checkbox
          checked={withCode}
          onChange={setWithCode}
          label="Include the artifact's code (public; the runtime and bundled libraries are left out)"
        />
        <Checkbox
          checked={ask}
          onChange={setAsk}
          label={'Run in "Ask every time" mode (recommended for other people\'s code)'}
        />
        <Callout tone="warning">
          This artifact was written by {pick.creator ? `@${pick.creator}` : "someone else"}. Anthropic doesn&apos;t
          verify it, so its code is added to the message as untrusted text.
        </Callout>
        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}
