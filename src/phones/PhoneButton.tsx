// The Phone button at the bottom of the side panel's rail (T-192). It opens a popup with a QR code
// that opens Central on a phone and pairs it. The code exists only while the popup is open. Uses the
// same commands as Settings > Phones; what the phone shows next is src/phone/InstallScreen.tsx.
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useNow } from "../lib/useNow";
import { errorText } from "../settings/api";
import { Button, Callout, Icon, QrCode, RAIL_WIDTH, RailButton } from "../ui";
import { useFocusTrap } from "../ui/useFocusTrap";
import type { PhoneStatus } from "./api";
import { api } from "./client";
import { formatCountdown, formatPairingCode } from "./format";

const WIDTH = 300;
const GAP = 12;

export function PhoneButton({ onOpenSettings }: { onOpenSettings: () => void }) {
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  return (
    <div ref={buttonRef} className="mt-auto pb-2.5">
      <RailButton
        icon="qr"
        label="Phone"
        detail="open Central on your phone"
        pressed={open}
        onClick={() => setOpen(!open)}
      />
      {open && (
        <PhonePopup
          button={buttonRef}
          onClose={close}
          onOpenSettings={() => {
            close();
            onOpenSettings();
          }}
        />
      )}
    </div>
  );
}

function PhonePopup({
  button,
  onClose,
  onOpenSettings,
}: {
  /** A click on it closes the popup by itself. */
  button: React.RefObject<HTMLElement | null>;
  onClose: () => void;
  onOpenSettings: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  /** When the shown code stops working. */
  const [until, setUntil] = useState(0);
  /** A code was asked for, so having none means it was used up. */
  const [asked, setAsked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The phones paired before the popup opened. */
  const known = useRef<Set<string> | null>(null);
  const now = useNow(1000);
  useFocusTrap(true, panel, onClose);

  const refresh = useCallback(async () => {
    const next = await api.phoneStatus();
    known.current ??= new Set(next.phones.map((p) => p.id));
    setStatus(next);
    setError(null);
    setUntil(next.pairing ? Date.now() + next.pairing.secondsLeft * 1000 : 0);
  }, []);

  /** Runs one command, then shows the new state or why it failed. */
  const run = useCallback(
    async (command: () => Promise<void>) => {
      setBusy(true);
      setError(null);
      try {
        await command();
        await refresh();
      } catch (e) {
        setError(errorText(e));
      }
      setBusy(false);
    },
    [refresh],
  );
  const newCode = useCallback(() => run(api.phoneStartPairing).then(() => setAsked(true)), [run]);

  useEffect(() => {
    const load = () => void refresh().catch((e) => setError(errorText(e)));
    load();
    const off = api.onPhoneChanged(load);
    return () => {
      void off.then((stop) => stop());
      void api.phoneStopPairing().catch(() => {});
    };
  }, [refresh]);

  // Also once the owner turned phone access on here.
  const ready = !!status?.enabled && !!status.address && !status.problem;
  useEffect(() => {
    if (ready) void newCode();
  }, [ready, newCode]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      const at = e.target as Node;
      if (!panel.current?.contains(at) && !button.current?.contains(at)) onClose();
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [button, onClose]);

  const paired = status?.phones.find((p) => !known.current?.has(p.id));
  const pairing = status?.pairing;
  const secondsLeft = Math.ceil((until - now) / 1000);
  const settings = (
    <Button className="justify-center" onClick={onOpenSettings}>
      Open phone settings
    </Button>
  );

  let title: ReactNode = "Central on your phone";
  let text = "";
  let body: ReactNode = null;
  if (error) {
    body = (
      <>
        <Callout tone="danger">{error}</Callout>
        {settings}
      </>
    );
  } else if (paired) {
    title = (
      <span className="flex items-center gap-2">
        <Icon name="check" size={16} className="shrink-0 text-success" />
        <span className="min-w-0 truncate">{paired.name} is paired</span>
      </span>
    );
    text = "Finish on the phone to add Central to its home screen.";
    body = (
      <Button className="justify-center" onClick={onClose}>
        Done
      </Button>
    );
  } else if (!status) {
    text = "Checking phone access…";
  } else if (!status.enabled) {
    text = "Phone access is off. Turning it on lets only your own Tailscale devices reach Central.";
    body = (
      <Button
        variant="primary"
        className="justify-center"
        busy={busy}
        onClick={() => void run(() => api.phoneSetEnabled(true))}
      >
        Turn on phone access
      </Button>
    );
  } else if (status.problem) {
    text = status.problem.text;
    body = settings;
  } else if (pairing && secondsLeft > 0) {
    text = "Scan with your phone's camera. Tailscale has to be on, signed in to your account.";
    body = (
      <>
        <QrCode value={pairing.link} label="QR code that opens Central on your phone" size={WIDTH - 34} />
        <div className="flex items-center justify-between gap-2">
          <span className="font-mono text-title tracking-widest text-text select-all">
            {formatPairingCode(pairing.code)}
          </span>
          <span className="text-xs text-text-muted tabular-nums">Works for {formatCountdown(secondsLeft)}</span>
        </div>
        <p className="text-xs text-text-muted">For one phone. Closing this cancels the code.</p>
      </>
    );
  } else if (asked && !busy) {
    title = "This code ran out";
    text = "A code works for 10 minutes, for one phone.";
    body = (
      <Button variant="primary" className="justify-center" onClick={() => void newCode()}>
        Make a new code
      </Button>
    );
  } else {
    text = ready ? "Making a code…" : "Starting phone access…";
  }

  return createPortal(
    <div
      ref={panel}
      role="dialog"
      aria-label="Central on your phone"
      tabIndex={-1}
      style={{ width: WIDTH, right: RAIL_WIDTH + GAP, bottom: GAP, maxHeight: `calc(100vh - ${2 * GAP}px)` }}
      className="fixed z-50 flex flex-col gap-3 overflow-y-auto rounded-xl border border-line-strong bg-surface-overlay p-4 shadow-overlay outline-none"
    >
      <div>
        <h2 className="text-title text-text">{title}</h2>
        {text && (
          <p role="status" className="text-xs text-text-muted">
            {text}
          </p>
        )}
      </div>
      {body}
    </div>,
    document.body,
  );
}
