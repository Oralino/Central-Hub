// Settings > Providers, "Central API" (T-205): connects the router the owner runs (FreeLLMAPI or
// OmniRoute) with its address and key, and shows whether it works. Mockup:
// brain/design/mockups/central-api-connect.png. Used by SettingsView.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Badge,
  Button,
  Callout,
  Field,
  FormField,
  inputClass,
  ProviderMark,
  SectionHeader,
  Segmented,
  Spinner,
} from "../ui";
import * as api from "./api";
import type { CentralApiView, RouterKind } from "./api";

export const ROUTERS: Record<RouterKind, { name: string; address: string; keyHint: string }> = {
  freellmapi: {
    name: "FreeLLMAPI",
    address: "http://127.0.0.1:31415",
    keyHint: "Copy it from the Keys page in FreeLLMAPI.",
  },
  omniroute: {
    name: "OmniRoute",
    address: "http://127.0.0.1:20128",
    keyHint: "Create one in the OmniRoute dashboard.",
  },
};
const OPTIONS = (Object.keys(ROUTERS) as RouterKind[]).map((value) => ({ value, label: ROUTERS[value].name }));

export function CentralApiSection({ onChanged }: { onChanged: () => void }) {
  const [view, setView] = useState<CentralApiView | null>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);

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

  /** Runs one change, shows what came of it and lets the provider list refresh. True when it worked. */
  async function run(job: () => Promise<CentralApiView>): Promise<boolean> {
    setBusy(true);
    setError(null);
    try {
      const next = await job();
      if (alive.current) setView(next);
      onChanged();
      return true;
    } catch (e) {
      if (alive.current) setError(String(e));
      return false;
    } finally {
      if (alive.current) setBusy(false);
    }
  }

  const connection = view?.connection ?? null;
  return (
    <section className="space-y-2.5">
      <SectionHeader title="Central API" />
      {!view ? (
        error ? (
          <Callout tone="danger">{error}</Callout>
        ) : (
          <p className="flex items-center gap-2 text-[12px] text-text-muted">
            <Spinner /> Checking your router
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
          }}
          onDisconnect={() => void run(api.disconnectCentralApi)}
        />
      ) : (
        <ConnectForm
          view={view}
          busy={busy}
          error={error}
          onConnect={(router, address, key) =>
            void run(() => api.connectCentralApi(router, address, key)).then((ok) => ok && setEditing(false))
          }
          onCancel={
            connection
              ? () => {
                  setError(null);
                  setEditing(false);
                }
              : undefined
          }
        />
      )}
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
  const { router, address } = view.connection!;
  const { name } = ROUTERS[router];
  const works = view.problem === null;
  return (
    <>
      <div className="rounded-lg border border-line bg-surface-card">
        <div className="flex items-center gap-3 p-3.5">
          <ProviderMark provider="freellm" />
          <div className="min-w-0 flex-1">
            <p className="text-[13px] text-text">
              Central API <span className="text-text-muted">through {name}</span>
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
              Open {name}
            </Button>
          ) : (
            <Button size="sm" icon="refresh" busy={busy} onClick={onCheck}>
              Check again
            </Button>
          )}
          <Button size="sm" disabled={busy} onClick={onChange}>
            Change router
          </Button>
          <span className="flex-1" />
          <Button size="sm" variant="ghost" disabled={busy} onClick={onDisconnect}>
            Disconnect
          </Button>
        </div>
      </div>
      <p className="text-[11px] text-text-muted">
        Provider keys, limits and which models it may use are set in {name}. Free models may keep what you send, so
        leave private code out.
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
  onConnect: (router: RouterKind, address: string, key: string | null) => void;
  onCancel?: () => void;
}) {
  const saved = view.connection;
  const [router, setRouter] = useState<RouterKind>(saved?.router ?? "freellmapi");
  const [address, setAddress] = useState(saved?.address ?? ROUTERS.freellmapi.address);
  // Read once on submit, so the key is never in React state.
  const key = useRef<HTMLInputElement>(null);
  const { name, keyHint } = ROUTERS[router];
  const keepsKey = saved !== null && view.maskedKey !== null && address.trim() === saved.address;

  /** The other router has its own usual address; one the owner typed stays. */
  function pick(next: RouterKind) {
    if (address.trim() === "" || address === ROUTERS[router].address) setAddress(ROUTERS[next].address);
    setRouter(next);
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    onConnect(router, address.trim(), key.current?.value.trim() || null);
  }

  return (
    <form onSubmit={submit} className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
      <p className="text-[12px] text-text-muted">
        Run FreeLLMAPI or OmniRoute and connect it here. It then shows up as Central API in chats, jobs and rosters, and
        picks the model itself.
      </p>
      <FormField label="Router">
        {() => (
          <div>
            <Segmented aria-label="Router" options={OPTIONS} value={router} onChange={pick} />
          </div>
        )}
      </FormField>
      <Field label="Address" mono spellCheck={false} value={address} onChange={(e) => setAddress(e.target.value)} />
      <FormField label="Key" hint={keepsKey ? "Leave it empty to keep the saved key." : keyHint}>
        {(control) => (
          <input
            {...control}
            ref={key}
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={keepsKey ? (view.maskedKey ?? undefined) : `Paste the key from ${name}`}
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
