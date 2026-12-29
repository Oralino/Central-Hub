// "Add your own" dialog for pasting a link, command or MCP JSON config (T-212).
// Opened from ExtensionsView (Installed or Discover); parses via readPastedExtension and hands
// the chosen entry + extracted values to ReviewDialog, or falls back to McpFormDialog.
// Never stores or logs the pasted text; clears state on close and unmount.
import { useEffect, useId, useState } from "react";
import type { CatalogueEntry, Pasted } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { pastedSummary } from "./discover";
import { Button, Dialog, Icon, Spinner, textareaClass } from "../ui";

const DEBOUNCE_MS = 300;

export default function AddOwnDialog({
  onClose,
  onReview,
  onManual,
}: {
  onClose: () => void;
  onReview: (entry: CatalogueEntry, values: Record<string, string>) => void;
  onManual: () => void;
}) {
  const [text, setText] = useState("");
  const [parsing, setParsing] = useState(false);
  const [items, setItems] = useState<Pasted[]>([]);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const inputId = useId();
  const radioName = useId();

  useEffect(() => {
    const trimmed = text.trim();
    if (!trimmed) {
      setParsing(false);
      setItems([]);
      setSelectedIdx(0);
      setError(null);
      return;
    }
    let alive = true;
    setParsing(true);
    setError(null);
    const timer = window.setTimeout(() => {
      api
        .readPastedExtension(trimmed)
        .then((res) => {
          if (!alive) return;
          setItems(res);
          setSelectedIdx(0);
          setError(res.length === 0 ? "Nothing could be read from that text." : null);
        })
        .catch((e) => {
          if (!alive) return;
          setItems([]);
          setSelectedIdx(0);
          setError(errorText(e));
        })
        .finally(() => {
          if (alive) setParsing(false);
        });
    }, DEBOUNCE_MS);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [text]);

  function clearAndClose() {
    setText("");
    setItems([]);
    setSelectedIdx(0);
    setError(null);
    onClose();
  }

  const selected = items[selectedIdx] ?? null;

  function openReview(entry: CatalogueEntry, values: Record<string, string>) {
    setText("");
    setItems([]);
    setError(null);
    onReview(entry, values);
  }

  function openManual() {
    setText("");
    setItems([]);
    setError(null);
    onManual();
  }

  const shown = selected?.entry.options[0]?.shown ?? null;

  return (
    <Dialog
      open
      onClose={clearAndClose}
      title="Add your own"
      size="md"
      footer={
        <>
          <Button size="sm" onClick={clearAndClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={!selected || parsing}
            onClick={() => selected && openReview(selected.entry, selected.values)}
          >
            Review
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1.5">
          <label htmlFor={inputId} className="text-[12px] text-text-secondary">
            Paste a link, a command or JSON
          </label>
          <textarea
            id={inputId}
            rows={4}
            spellCheck={false}
            autoComplete="off"
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="claude mcp add --transport http linear https://mcp.linear.app/mcp"
            className={`${textareaClass} resize-y font-mono text-[12px]`}
          />
        </div>

        {parsing && (
          <div className="flex items-center gap-2 text-[12px] text-text-muted" role="status" aria-live="polite">
            <Spinner size={13} />
            <span>Reading pasted text</span>
          </div>
        )}

        {!parsing && error && (
          <p role="alert" className="text-[12px] wrap-anywhere text-danger">
            {error}
          </p>
        )}

        {!parsing && items.length === 1 && selected && (
          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-3">
            <div className="flex items-center gap-2 text-[13px] font-medium text-text">
              <Icon name="check" size={14} className="shrink-0 text-success" />
              <span className="min-w-0 break-words">{pastedSummary(items)}</span>
            </div>
            {shown && <div className="font-mono text-[12px] break-all text-text-secondary">{shown}</div>}
            {selected.listed && (
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-2 text-[12px] text-text-secondary">
                <span>It matches {selected.listed.title} in the catalogue.</span>
                <Button size="sm" onClick={() => selected.listed && openReview(selected.listed, selected.values)}>
                  Use that one
                </Button>
              </div>
            )}
          </div>
        )}

        {!parsing && items.length > 1 && (
          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-3">
            <div className="flex items-center gap-2 text-[13px] font-medium text-text">
              <Icon name="check" size={14} className="shrink-0 text-success" />
              <span>{pastedSummary(items)}. Pick one to review.</span>
            </div>
            <div role="radiogroup" aria-label="Choose a server" className="flex flex-col gap-1.5">
              {items.map((item, idx) => {
                const picked = idx === selectedIdx;
                const itemShown = item.entry.options[0]?.shown ?? "";
                return (
                  <label
                    key={`${item.entry.id}-${idx}`}
                    className={`flex cursor-pointer items-start gap-2.5 rounded-lg border px-2.5 py-2 transition-colors ${
                      picked ? "border-accent bg-surface-raised" : "border-line bg-surface-sunk hover:bg-surface-raised"
                    }`}
                  >
                    <input
                      type="radio"
                      name={radioName}
                      checked={picked}
                      onChange={() => setSelectedIdx(idx)}
                      className="mt-0.5 shrink-0 accent-current"
                    />
                    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                      <span className="text-[13px] font-medium text-text">{item.entry.title}</span>
                      {itemShown && (
                        <span className="font-mono text-[11px] break-all text-text-muted">{itemShown}</span>
                      )}
                    </span>
                  </label>
                );
              })}
            </div>
            {selected?.listed && (
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-2 text-[12px] text-text-secondary">
                <span>It matches {selected.listed.title} in the catalogue.</span>
                <Button size="sm" onClick={() => selected.listed && openReview(selected.listed, selected.values)}>
                  Use that one
                </Button>
              </div>
            )}
          </div>
        )}

        <div className="pt-1">
          <Button variant="ghost" size="sm" onClick={openManual}>
            Fill in the details by hand
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
