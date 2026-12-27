// Settings > Phones (T-188): manages Tailscale-backed phone access in four states (off, pairing,
// on, problem). Talks to src-tauri/src/phone via `src/phones/client.ts`, refreshes on
// "phone-changed" and every 5 s while pairing is open, and never logs or prints pairing codes.
import { useCallback, useEffect, useRef, useState } from "react";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import { errorText } from "../settings/api";
import { Badge, Button, Callout, ConfirmDialog, Icon, QrCode, SectionHeader, Toggle, useToast } from "../ui";
import { TAILSCALE_DOWNLOAD_URL, type PhoneRow, type PhoneStatus, type TailscaleState } from "./api";
import { api } from "./client";
import { formatCountdown, formatPairingCode, formatPhoneActivity, shortMachineName } from "./format";

const PAIRING_POLL_MS = 5_000;

type PairingView = "closed" | "active" | "expired";

/** Renders the Settings > Phones page across its off, pairing, on, and problem states. */
export function PhonesSettings() {
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  const [tailscale, setTailscale] = useState<TailscaleState | null>(null);
  const [pairingView, setPairingView] = useState<PairingView>("closed");
  const [secondsLeft, setSecondsLeft] = useState(0);
  const [nowMs, setNowMs] = useState(() => Date.now());

  const [toggling, setToggling] = useState(false);
  const [togglingTarget, setTogglingTarget] = useState<boolean | null>(null);
  const [startingPair, setStartingPair] = useState(false);
  const [savingConfirm, setSavingConfirm] = useState(false);
  const [removingPhone, setRemovingPhone] = useState<PhoneRow | null>(null);
  const [removingBusy, setRemovingBusy] = useState(false);
  const [confirmDisableOpen, setConfirmDisableOpen] = useState(false);
  const [copied, setCopied] = useState<"address" | "link" | null>(null);
  const [error, setError] = useState<string | null>(null);

  const togglingRef = useRef(false);
  const knownPhoneIdsRef = useRef<Set<string> | null>(null);
  const pairingViewRef = useRef<PairingView>("closed");
  pairingViewRef.current = pairingView;
  const cancellingPairRef = useRef(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);

  const toast = useToast();
  const openExternal = useOpenExternal();

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
    };
  }, []);

  /** Applies a fresh `PhoneStatus` snapshot, syncing pairing countdown and detecting newly paired phones. */
  const applyStatus = useCallback(
    (next: PhoneStatus) => {
      const prevIds = knownPhoneIdsRef.current;
      const nextIds = new Set(next.phones.map((p) => p.id));
      const added = prevIds ? next.phones.filter((p) => !prevIds.has(p.id)) : [];
      knownPhoneIdsRef.current = nextIds;

      setStatus(next);
      setNowMs(Date.now());

      if (!next.enabled || !next.address || next.problem) {
        setPairingView("closed");
        setSecondsLeft(0);
        return;
      }

      if (added.length > 0 && pairingViewRef.current !== "closed") {
        setPairingView("closed");
        setSecondsLeft(0);
        for (const phone of added) {
          toast.show({ tone: "success", message: `${phone.name} is paired` });
        }
        return;
      }

      if (next.pairing) {
        setPairingView("active");
        setSecondsLeft(next.pairing.secondsLeft);
      } else if (pairingViewRef.current === "active" && !cancellingPairRef.current) {
        setPairingView("expired");
        setSecondsLeft(0);
      }
    },
    [toast],
  );

  const refreshStatus = useCallback(async () => {
    try {
      const next = await api.phoneStatus();
      if (!mountedRef.current) return;
      applyStatus(next);
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    }
  }, [applyStatus]);

  const refreshTailscale = useCallback(async () => {
    try {
      const next = await api.phoneTailscale();
      if (mountedRef.current) setTailscale(next);
    } catch {
      if (mountedRef.current) setTailscale({ kind: "signedOut" });
    }
  }, []);

  useEffect(() => {
    void refreshStatus();
    void refreshTailscale();
    let active = true;
    let unlisten: (() => void) | null = null;
    void api
      .onPhoneChanged(() => {
        if (active) void refreshStatus();
      })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refreshStatus, refreshTailscale]);

  // Refresh Tailscale readiness whenever phone access is off.
  const isDisabled = status !== null && !status.enabled;
  useEffect(() => {
    if (isDisabled) {
      void refreshTailscale();
    }
  }, [isDisabled, refreshTailscale]);

  // Poll status every 5 s and tick the local countdown only while pairing is active.
  useEffect(() => {
    if (pairingView !== "active") return;
    const poll = setInterval(() => {
      void refreshStatus();
    }, PAIRING_POLL_MS);
    const tick = setInterval(() => {
      setSecondsLeft((prev) => {
        if (prev <= 1) {
          setPairingView("expired");
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => {
      clearInterval(poll);
      clearInterval(tick);
    };
  }, [pairingView, refreshStatus]);

  async function handleSetEnabled(on: boolean) {
    if (togglingRef.current) return;
    togglingRef.current = true;
    setToggling(true);
    setTogglingTarget(on);
    setError(null);
    try {
      await api.phoneSetEnabled(on);
      await refreshStatus();
      await refreshTailscale();
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    } finally {
      togglingRef.current = false;
      if (mountedRef.current) {
        setToggling(false);
        setTogglingTarget(null);
      }
    }
  }

  async function handleStartPairing() {
    if (startingPair) return;
    setStartingPair(true);
    setError(null);
    try {
      await api.phoneStartPairing();
      await refreshStatus();
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    } finally {
      if (mountedRef.current) setStartingPair(false);
    }
  }

  async function handleCancelPairing() {
    cancellingPairRef.current = true;
    setPairingView("closed");
    setSecondsLeft(0);
    setError(null);
    try {
      await api.phoneStopPairing();
      await refreshStatus();
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    } finally {
      cancellingPairRef.current = false;
    }
  }

  async function handleRemovePhone() {
    if (!removingPhone || removingBusy) return;
    const target = removingPhone;
    setRemovingBusy(true);
    setError(null);
    try {
      await api.phoneRemove(target.id);
      if (mountedRef.current) {
        setRemovingPhone(null);
        toast.show({ tone: "success", message: `${target.name} removed` });
      }
      await refreshStatus();
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    } finally {
      if (mountedRef.current) setRemovingBusy(false);
    }
  }

  async function commitConfirm(on: boolean) {
    if (savingConfirm) return;
    setSavingConfirm(true);
    setError(null);
    try {
      await api.phoneSetConfirm(on);
      if (mountedRef.current) setConfirmDisableOpen(false);
      await refreshStatus();
    } catch (e) {
      if (mountedRef.current) setError(errorText(e));
    } finally {
      if (mountedRef.current) setSavingConfirm(false);
    }
  }

  function handleToggleConfirm(next: boolean) {
    if (!next) {
      setConfirmDisableOpen(true);
      return;
    }
    void commitConfirm(true);
  }

  function handleCopy(kind: "address" | "link", text: string) {
    void navigator.clipboard.writeText(text).then(
      () => {
        if (!mountedRef.current) return;
        setCopied(kind);
        if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
        copyTimerRef.current = setTimeout(() => {
          if (mountedRef.current) setCopied(null);
        }, 2000);
      },
      () => {
        if (mountedRef.current) {
          toast.show({ tone: "danger", message: "Could not copy to clipboard." });
        }
      },
    );
  }

  const enabled = status?.enabled ?? false;
  const address = status?.address ?? null;
  const problem = status?.problem ?? null;
  const phones = status?.phones ?? [];
  const pairing = status?.pairing ?? null;
  const ready = enabled && address !== null && problem === null;

  const headerBadge = toggling ? (
    <Badge tone="accent" dot="running">
      {togglingTarget ? "Turning on…" : "Turning off…"}
    </Badge>
  ) : !enabled ? null : problem ? (
    <Badge tone="warning" icon="alert">
      Not working
    </Badge>
  ) : address ? (
    <Badge tone="success" icon="check">
      On
    </Badge>
  ) : (
    <Badge tone="accent" dot="running">
      Starting…
    </Badge>
  );

  const pairedPhonesSection = (
    <div className="flex flex-col gap-2">
      <SectionHeader title="Paired phones" />
      {phones.length === 0 ? (
        <p className="text-xs text-text-muted">No phones paired yet. Use Add phone to pair one.</p>
      ) : (
        <div className="divide-y divide-line border-t border-line">
          {phones.map((phone) => (
            <div key={phone.id} className="flex items-center gap-3 py-2.5">
              <div className="min-w-0 flex-1">
                <p className="truncate text-text">{phone.name}</p>
                <p className="text-xs text-text-muted">{formatPhoneActivity(phone.addedMs, phone.lastUsedMs, nowMs)}</p>
              </div>
              {phone.hasPasskey ? (
                <Badge tone="success" icon="check">
                  Fingerprint set up
                </Badge>
              ) : (
                <Badge tone="warning" icon="alert">
                  No fingerprint yet
                </Badge>
              )}
              <Button size="sm" onClick={() => setRemovingPhone(phone)}>
                Remove
              </Button>
            </div>
          ))}
        </div>
      )}
    </div>
  );

  return (
    <section className="flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <h3 className="text-title text-text">Phones</h3>
          <p className="text-xs text-text-muted">
            Use Central from your iPhone or Android phone. This PC has to be on, with Central running.
          </p>
        </div>
        {headerBadge}
        <Toggle
          checked={enabled}
          busy={toggling}
          disabled={status === null}
          aria-label="Phone access"
          onChange={(next) => void handleSetEnabled(next)}
        />
      </div>

      {error && <Callout tone="danger">{error}</Callout>}

      {status === null ? (
        <p className="text-xs text-text-muted">Checking phone access…</p>
      ) : !enabled ? (
        <div className="divide-y divide-line border-t border-line">
          <div className="flex items-center gap-2.5 py-2.5">
            <span
              className={`flex size-5.5 shrink-0 items-center justify-center rounded-full text-xs ${
                tailscale?.kind === "ready" ? "bg-success-tint text-success" : "bg-surface-raised text-text-secondary"
              }`}
              aria-hidden="true"
            >
              {tailscale?.kind === "ready" ? <Icon name="check" size={12} /> : "1"}
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-text">Install Tailscale on this PC</p>
              <p className="text-xs text-text-muted">
                {tailscale === null
                  ? "Checking Tailscale…"
                  : tailscale.kind === "ready"
                    ? `Connected as ${shortMachineName(tailscale.name)}`
                    : tailscale.kind === "signedOut"
                      ? "Open Tailscale and sign in"
                      : "Install Tailscale so only your own devices can reach Central."}
              </p>
            </div>
            {tailscale?.kind === "notInstalled" && (
              <Button size="sm" icon="external" onClick={() => openExternal(() => openLink(TAILSCALE_DOWNLOAD_URL))}>
                Get Tailscale
              </Button>
            )}
          </div>

          <div className="flex items-center gap-2.5 py-2.5">
            <span
              className="flex size-5.5 shrink-0 items-center justify-center rounded-full bg-surface-raised text-xs text-text-secondary"
              aria-hidden="true"
            >
              2
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-text">Install Tailscale on your phone</p>
              <p className="text-xs text-text-muted">
                Sign in with the same account, and keep Use Tailscale DNS on in its settings.
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2.5 py-2.5">
            <span
              className="flex size-5.5 shrink-0 items-center justify-center rounded-full bg-surface-raised text-xs text-text-secondary"
              aria-hidden="true"
            >
              3
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-text">Turn on phone access</p>
              <p className="text-xs text-text-muted">
                Only your own Tailscale devices can reach it. Nothing is opened to the internet.
              </p>
            </div>
            <Button variant="primary" busy={toggling} onClick={() => void handleSetEnabled(true)}>
              {toggling ? "Turning on…" : "Turn on"}
            </Button>
          </div>
        </div>
      ) : problem ? (
        <>
          <div role="alert" className="flex flex-col gap-2.5 rounded-lg border border-warning bg-warning-tint p-3.5">
            <p className="font-semibold text-text">{problem.text}</p>
            {problem.link && (
              <p className="text-text-secondary">Open the page, approve it, then try again. You do this once.</p>
            )}
            <div className="flex flex-wrap items-center gap-2">
              {tailscale?.kind === "notInstalled" && (
                <Button icon="external" onClick={() => openExternal(() => openLink(TAILSCALE_DOWNLOAD_URL))}>
                  Get Tailscale
                </Button>
              )}
              {problem.link && (
                <Button onClick={() => openExternal(() => openLink(problem.link ?? undefined))}>Open Tailscale</Button>
              )}
              <Button variant="primary" busy={toggling} onClick={() => void handleSetEnabled(true)}>
                {toggling ? "Trying again…" : "Try again"}
              </Button>
            </div>
          </div>
          {phones.length > 0 && pairedPhonesSection}
        </>
      ) : !ready ? (
        <>
          <Callout tone="info">Starting phone access…</Callout>
          {phones.length > 0 && pairedPhonesSection}
        </>
      ) : pairingView !== "closed" ? (
        <div className="rounded-lg border border-line-strong p-4">
          {pairingView === "active" && pairing ? (
            <div className="flex flex-wrap items-start gap-4.5">
              <QrCode value={pairing.link} size={168} label="QR code for pairing a phone with Central" />
              <div className="flex min-w-0 flex-1 flex-col gap-2">
                <p className="font-semibold text-text">Scan this with your phone&apos;s camera</p>
                <p className="text-xs text-text-muted">
                  On iPhone, add the page to the home screen first, open it from there, then type the code.
                </p>
                <p className="font-mono text-2xl leading-8 font-medium tracking-widest text-text tabular-nums select-all">
                  {formatPairingCode(pairing.code)}
                </p>
                <p className="text-xs text-text-muted tabular-nums">
                  Works once, for another {formatCountdown(secondsLeft)}
                </p>
                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <Button size="sm" onClick={() => handleCopy("link", pairing.link)}>
                    {copied === "link" ? "Copied" : "Copy link"}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => void handleCancelPairing()}>
                    Cancel
                  </Button>
                </div>
              </div>
            </div>
          ) : (
            <div role="status" className="flex flex-col gap-2.5">
              <p className="font-semibold text-text">That code ran out</p>
              <p className="text-xs text-text-muted">
                Pairing codes work once for ten minutes. Make a new code to pair your phone.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Button size="sm" variant="primary" busy={startingPair} onClick={() => void handleStartPairing()}>
                  {startingPair ? "Making code…" : "Make a new code"}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setPairingView("closed")}>
                  Cancel
                </Button>
              </div>
            </div>
          )}
        </div>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <span className="min-w-0 flex-1 font-mono text-xs break-all text-text">{address}</span>
            <Button size="sm" onClick={() => handleCopy("address", address)}>
              {copied === "address" ? "Copied" : "Copy"}
            </Button>
            <Button variant="primary" busy={startingPair} onClick={() => void handleStartPairing()}>
              {startingPair ? "Starting…" : "Add phone"}
            </Button>
          </div>

          {pairedPhonesSection}

          <div className="flex flex-col gap-2">
            <SectionHeader title="Safety" />
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0 flex-1">
                <p className="text-text">Confirm risky steps on the phone</p>
                <p className="text-xs text-text-muted">
                  Merges, deletes, Full access, pull requests, keys and settings ask for a fingerprint or Face ID. Off,
                  anyone holding an unlocked paired phone can do them.
                </p>
              </div>
              <Toggle
                checked={status.confirm}
                busy={savingConfirm}
                aria-label="Confirm risky steps on the phone"
                onChange={handleToggleConfirm}
              />
            </div>
          </div>
        </>
      )}

      <ConfirmDialog
        open={removingPhone !== null}
        title={removingPhone ? `Remove ${removingPhone.name}?` : "Remove phone?"}
        tone="danger"
        confirmLabel="Remove phone"
        cancelLabel="Keep phone"
        busy={removingBusy}
        onConfirm={() => void handleRemovePhone()}
        onCancel={() => setRemovingPhone(null)}
      >
        {removingPhone
          ? `${removingPhone.name} will be signed out right away and won't be able to reach Central until you pair it again.`
          : null}
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmDisableOpen}
        title="Turn off confirmation on the phone?"
        tone="danger"
        confirmLabel="Turn off confirmation"
        cancelLabel="Keep it on"
        busy={savingConfirm}
        onConfirm={() => void commitConfirm(false)}
        onCancel={() => setConfirmDisableOpen(false)}
      >
        Anyone holding an unlocked paired phone will be able to merge, delete, switch to Full access, open pull
        requests, and change keys and settings without a fingerprint or Face ID.
      </ConfirmDialog>
    </section>
  );
}
