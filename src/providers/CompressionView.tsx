// The Compression tab of the API providers page (T-193): how much of what commands print is taken
// out before a request goes to a provider, and what that saved. The rules live in
// src-tauri/src/routing/compress.rs.
import { useEffect, useId, useState } from "react";
import { Badge, Callout, SectionHeader } from "../ui";
import { errorText, type Compression, type CompressionLevel } from "./api";
import { api } from "./client";
import { compressionSummary } from "./display";

const LEVELS: { value: CompressionLevel; label: string; hint: string; recommended?: boolean }[] = [
  { value: "off", label: "Off", hint: "Send everything as it is." },
  {
    value: "standard",
    label: "Standard",
    hint: "Drops colour codes, progress bars, repeated lines, passing tests and output already sent once.",
    recommended: true,
  },
  {
    value: "strong",
    label: "Strong",
    hint: "Also cuts the middle of long output, keeping errors, and drops the oldest results when a chat nearly fills the model.",
  },
];

/** Totals, then the three levels as radio rows; a choice is saved at once. */
export function CompressionView() {
  const [state, setState] = useState<Compression | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const name = useId();

  useEffect(() => {
    api.apiCompression().then(setState, (e) => setError(errorText(e)));
  }, []);

  async function pick(level: CompressionLevel) {
    setBusy(true);
    setError(null);
    try {
      setState(await api.setApiCompression(level));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const summary = state ? compressionSummary(state) : null;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
      <div className="flex max-w-3xl flex-col gap-5">
        {error && (
          <Callout tone="danger">
            <p role="alert">{error}</p>
          </Callout>
        )}
        {summary && (
          <div>
            <p className="text-[20px] leading-snug tracking-tight text-text">{summary.title}</p>
            <p className="text-xs text-text-secondary">
              {summary.detail} Your messages, instructions and files stay exact; only what commands print gets shorter.
            </p>
          </div>
        )}
        <section>
          <SectionHeader title="Level" className="mb-2" />
          <div role="radiogroup" aria-label="Compression level">
            {LEVELS.map((l) => (
              <label
                key={l.value}
                className={`flex cursor-pointer items-start gap-3 border-t border-line px-2 py-3 ${
                  state?.level === l.value ? "rounded-md bg-surface-raised" : "hover:bg-surface-sunk"
                }`}
              >
                <input
                  type="radio"
                  name={name}
                  value={l.value}
                  checked={state?.level === l.value}
                  disabled={busy || state === null}
                  onChange={() => void pick(l.value)}
                  className="mt-0.5 size-4 shrink-0 accent-primary outline-none focus-visible:shadow-focus"
                />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-2 text-text">
                    {l.label}
                    {l.recommended && <Badge>Recommended</Badge>}
                  </span>
                  <span className="block text-xs text-text-muted">{l.hint}</span>
                </span>
              </label>
            ))}
          </div>
        </section>
        <p className="px-2 text-xs text-text-muted">
          Used only for API providers. Your Claude, Codex and Antigravity plans and local models aren&apos;t changed.
        </p>
      </div>
    </div>
  );
}
