// Names a team (T-144): renaming the open one, or the copy a duplicate makes.
import { useEffect, useState } from "react";
import { Button, Dialog, Field } from "../ui";

export function TeamNameDialog({
  open,
  title,
  initial,
  confirmLabel,
  taken,
  onClose,
  onConfirm,
}: {
  open: boolean;
  title: string;
  initial: string;
  confirmLabel: string;
  /** Names other teams have. */
  taken: string[];
  onClose: () => void;
  onConfirm: (name: string) => void;
}) {
  const [name, setName] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    setName(initial);
    setError(null);
  }, [open, initial]);
  const submit = () => {
    const clean = name.trim();
    if (!clean) return setError("Enter a name for the team.");
    if (taken.some((t) => t.toLowerCase() === clean.toLowerCase())) return setError("Another team has this name.");
    onConfirm(clean);
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title={title}
      onSubmit={submit}
      footer={
        <>
          <Button size="sm" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit">
            {confirmLabel}
          </Button>
        </>
      }
    >
      <Field
        label="Team name"
        value={name}
        maxLength={60}
        autoFocus
        onChange={(e) => setName(e.target.value)}
        error={error ?? undefined}
      />
    </Dialog>
  );
}
