// Renames a chat (T-186), from a chat row's menu in the sidebar (`ProjectsTree`). The name is kept
// by Central only; "Use original name" drops it again.
import { useEffect, useState } from "react";
import { Button, Dialog, Field } from "../ui";
import { NAME_CHARS, type ChatSummary } from "./api";

export function ChatNameDialog({
  chat,
  where,
  renamed,
  onClose,
  onRename,
}: {
  /** The chat being renamed; null keeps the dialog closed. */
  chat: ChatSummary | null;
  /** Tool and folder, under the title. */
  where: string;
  /** The owner named it before, so it can go back to its own title. */
  renamed: boolean;
  onClose: () => void;
  /** Null goes back to the chat's own title. Rejects with the reason it couldn't be saved. */
  onRename: (chat: ChatSummary, name: string | null) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // Keyed on the chat's id, so a list refresh doesn't overwrite what is being typed.
  const id = chat?.id;
  const title = chat?.title;
  useEffect(() => {
    setName(title ?? "");
    setError(null);
    setSaving(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  const save = async (next: string | null) => {
    if (!chat || saving) return;
    setSaving(true);
    try {
      await onRename(chat, next);
    } catch (e) {
      setError(typeof e === "string" ? e : "Couldn't rename this chat.");
    } finally {
      setSaving(false);
    }
  };
  const submit = () => {
    const clean = name.trim();
    if (!clean) return setError("Enter a name for the chat.");
    // Unchanged: keep following the chat's own title.
    if (clean === title) return onClose();
    void save(clean);
  };
  return (
    <Dialog
      open={chat !== null}
      onClose={onClose}
      size="sm"
      title="Rename chat"
      description={`${where}. The name shows in Central only.`}
      onSubmit={submit}
      footer={
        <>
          {renamed && (
            <Button variant="ghost" size="sm" className="mr-auto" disabled={saving} onClick={() => void save(null)}>
              Use original name
            </Button>
          )}
          <Button size="sm" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit" busy={saving}>
            Rename
          </Button>
        </>
      }
    >
      <Field
        label="Chat name"
        value={name}
        maxLength={NAME_CHARS}
        autoFocus
        onChange={(e) => {
          setName(e.target.value);
          setError(null);
        }}
        error={error ?? undefined}
      />
    </Dialog>
  );
}
