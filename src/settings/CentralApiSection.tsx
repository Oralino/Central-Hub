// Settings > Providers, "Central API" (T-205): connects the FreeLLMAPI the owner runs with its
// address and key, and shows whether it works. Mockup:
// brain/design/mockups/central-api-connect.png. Used by SettingsView.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Badge, Button, Callout, Field, FormField, inputClass, ProviderMark, SectionHeader, Spinner } from "../ui";
import * as api from "./api";
import type { CentralApiView } from "./api";

const NAME = "FreeLLMAPI";
const USUAL_ADDRESS = "http://127.0.0.1:31415";

export function CentralApiSection({ onChanged }: { onChanged: () => void }) {
  const [view, setView] = useState<CentralApiView | null>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);
  const body = useRef<HTMLDivElement>(null);
  /** The button just used goes away with the form or card, so the keyboard stays in this section. */
  const keepFocus = () => requestAnimationFrame(() => body.current?.focus());

  useEffect(() => {
    alive.current = true;
    api
      .centralApiStatus()
      .then((v) => alive.current && setView(v))
      .catch((e) => alive.current && setError(String(e)));
    return () => {
      alive.current = false;
    };
  }, []);

  /** Runs one change, shows what came of it and lets the provider list refresh. */
  async function run(job: () => Promise<CentralApiView>) {
    setBusy(true);
    setError(null);
    try {
      const next = await job();
      if (alive.current) {
        setView(next);
        setEditing(false);
        keepFocus();
      }
      onChanged();
    } catch (e) {
      if (alive.current) setError(String(e));
    } finally {
      if (alive.current) setBusy(false);
    }
  }

  const connection = view?.connection ?? null;
  return (
    <section className="space-y-2.5">
      <SectionHeader title="Central API" />
      <div ref={body} tabIndex={-1} className="space-y-2.5 outline-none">
        {!view ? (
          error ? (
            <Callout tone="danger">{error}</Callout>
          ) : (
            <p className="flex items-center gap-2 text-[12px] text-text-muted">
              <Spinner /> Checking FreeLLMAPI
            </p>
          )
        ) : connection && !editing ? (
          <Connected
            view={view}
            busy={busy}
            error={error}
            onCheck={() => void run(api.centralApiStatus)}
            onChange={() => {
              setError(null);
              setEditing(true);
              keepFocus();
            }}
            onDisconnect={() => void run(api.disconnectCentralApi)}
          />
        ) : (
          <ConnectForm
            view={view}
            busy={busy}
            error={error}
            onConnect={(address, key) => void run(() => api.connectCentralApi(address, key))}
            onCancel={
              connection
                ? () => {
                    setError(null);
                    setEditing(false);
                    keepFocus();
                  }
                : undefined
            }
          />
        )}
      </div>
    </section>
  );
}

/** The router in use: its state, what it offers, and what can be done with it. */
function Connected({
  view,
  busy,
  error,
  onCheck,
  onChange,
  onDisconnect,
}: {
  view: CentralApiView;
  busy: boolean;
  error: string | null;
  onCheck: () => void;
  onChange: () => void;
  onDisconnect: () => void;
}) {
  const { address } = view.connection!;
  const works = view.problem === null;
  return (
    <>
      <div className="rounded-lg border border-line bg-surface-card">
        <div className="flex items-center gap-3 p-3.5">
          <ProviderMark provider="freellm" />
          <div className="min-w-0 flex-1">
            <p className="text-[13px] text-text">
              Central API <span className="text-text-muted">through {NAME}</span>
            </p>
            <p className="truncate font-mono text-[11px] text-text-muted">{address}</p>
          </div>
          <span aria-live="polite">
            <Badge tone={works ? "success" : "warning"} icon={works ? "check" : "alert"}>
              {works ? "Connected" : "Not working"}
            </Badge>
          </span>
        </div>
        <dl className="divide-y divide-line border-y border-line text-[12px]">
          <Fact label="Model" value="auto" />
          {works && <Fact label="Models it offers" value={String(view.modelCount)} />}
          <Fact label="Key" value={view.maskedKey ?? "none"} />
        </dl>
        {(view.problem ?? error) && (
          <div className="p-3.5 pb-0">
            <Callout tone="warning">{error ?? view.problem}</Callout>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2 p-3.5">
          {works ? (
            <Button size="sm" icon="external" onClick={() => void openUrl(address)}>
              Open {NAME}
            </Button>
          ) : (
            <Button size="sm" icon="refresh" busy={busy} onClick={onCheck}>
              Check again
            </Button>
          )}
          <Button size="sm" disabled={busy} onClick={onChange}>
            Change
          </Button>
          <span className="flex-1" />
          <Button size="sm" variant="ghost" disabled={busy} onClick={onDisconnect}>
            Disconnect
          </Button>
        </div>
      </div>
      <p className="text-[11px] text-text-muted">
        Provider keys, limits and which models it may use are set in {NAME}. Free models may keep what you send, so
        leave private code out. Chats with Claude Code tools start slim, as free models have little room: with the
        project's rules, but without your global rules, extensions, skills and team.
      </p>
    </>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex justify-between gap-4 px-3.5 py-2">
      <dt className="text-text-secondary">{label}</dt>
      <dd className="font-mono text-text">{value}</dd>
    </div>
  );
}

function ConnectForm({
  view,
  busy,
  error,
  onConnect,
  onCancel,
}: {
  view: CentralApiView;
  busy: boolean;
  error: string | null;
  onConnect: (address: string, key: string | null) => void;
  onCancel?: () => void;
}) {
  const saved = view.connection;
  const [address, setAddress] = useState(saved?.address ?? USUAL_ADDRESS);
  // Read once on submit, so the key is never in React state.
  const key = useRef<HTMLInputElement>(null);
  const keepsKey = saved !== null && view.maskedKey !== null && address.trim() === saved.address;

  function submit(e: FormEvent) {
    e.preventDefault();
    onConnect(address.trim(), key.current?.value.trim() || null);
  }

  return (
    <form onSubmit={submit} className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
      <p className="text-[12px] text-text-muted">
        Run FreeLLMAPI and connect it here. It then shows up as Central API in chats, jobs and rosters, and picks the
        model itself.
      </p>
      <Field label="Address" mono spellCheck={false} value={address} onChange={(e) => setAddress(e.target.value)} />
      <FormField
        label="Key"
        hint={keepsKey ? "Leave it empty to keep the saved key." : "Copy it from the Keys page in FreeLLMAPI."}
      >
        {(control) => (
          <input
            {...control}
            ref={key}
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={keepsKey ? (view.maskedKey ?? undefined) : `Paste the key from ${NAME}`}
            className={inputClass({ mono: true })}
          />
        )}
      </FormField>
      {error && <Callout tone="warning">{error}</Callout>}
      <div className="flex items-center gap-2">
        <p className="flex-1 text-[11px] text-text-muted">The key is kept in Windows Credential Manager.</p>
        {onCancel && (
          <Button size="sm" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
        )}
        <Button size="sm" variant="primary" type="submit" busy={busy}>
          {error ? "Try again" : "Connect"}
        </Button>
      </div>
    </form>
  );
}
