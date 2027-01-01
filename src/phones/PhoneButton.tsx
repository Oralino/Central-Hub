// The Phone button at the bottom of the side panel's rail (T-192). It opens a popup with a QR code
// that opens Central on a phone and pairs it. The code exists only while the popup is open. Uses the
// same commands as Settings > Phones; what the phone shows next is src/phone/InstallScreen.tsx.
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useNow } from "../lib/useNow";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import { errorText } from "../settings/api";
import { Button, Callout, Icon, QrCode, RAIL_WIDTH, RailButton } from "../ui";
import { useFocusTrap } from "../ui/useFocusTrap";
import { TAILSCALE_DOWNLOAD_URL, type PhoneStatus, type TailscaleState } from "./api";
import { api } from "./client";
import { formatCountdown, formatPairingCode } from "./format";

const WIDTH = 300;
const GAP = 12;
/** How often to look whether Tailscale is connected yet. */
const TAILSCALE_CHECK_MS = 3000;

/** Making and cancelling a code, one after the other: the PC runs commands side by side, so a quick
 * close could else cancel before the code exists and leave it open. */
let last: Promise<unknown> = Promise.resolve();
function inOrder(command: () => Promise<void>): Promise<void> {
  const next = last.then(command, command);
  last = next;
  return next;
}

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
  const [tailscale, setTailscale] = useState<TailscaleState | null>(null);
  /** Shows how to set up Tailscale on the phone instead of Central's code. */
  const [help, setHelp] = useState(false);
  /** When the shown code stops working. */
  const [until, setUntil] = useState(0);
  /** A code was asked for, so having none means it was used up. */
  const [asked, setAsked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The phones paired before the popup opened. */
  const known = useRef<Set<string> | null>(null);
  /** Phone access was tried again after an earlier problem. */
  const retried = useRef(false);
  const now = useNow(1000);
  const openExternal = useOpenExternal();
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
  const newCode = useCallback(() => run(() => inOrder(api.phoneStartPairing)).then(() => setAsked(true)), [run]);

  useEffect(() => {
    const load = () => void refresh().catch((e) => setError(errorText(e)));
    load();
    const off = api.onPhoneChanged(load);
    return () => {
      void off.then((stop) => stop());
      void inOrder(api.phoneStopPairing).catch(() => {});
    };
  }, [refresh]);

  // Until Tailscale is connected: installing it and signing in happen outside Central.
  const connected = tailscale?.kind === "ready";
  useEffect(() => {
    if (connected) return;
    let alive = true;
    let timer: number | undefined;
    const check = async () => {
      const next = await api.phoneTailscale().catch((): TailscaleState => ({ kind: "signedOut" }));
      if (!alive) return;
      setTailscale(next);
      timer = window.setTimeout(() => void check(), TAILSCALE_CHECK_MS);
    };
    void check();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [connected]);

  // The problem may be from before Tailscale was connected, so try once more.
  const problem = !!status?.enabled && !!status.problem;
  useEffect(() => {
    if (!connected || !problem || retried.current) return;
    retried.current = true;
    void run(() => api.phoneSetEnabled(true));
  }, [connected, problem, run]);

  // Also once the owner turned phone access on here.
  const ready = connected && !!status?.enabled && !!status.address && !status.problem;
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

  const waiting = <p className="text-xs text-text-muted">This goes on by itself once you're signed in.</p>;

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
  } else if (!status || !tailscale) {
    text = "Checking phone access…";
  } else if (tailscale.kind === "notInstalled") {
    title = "Get Tailscale first";
    text =
      "Your phone reaches this PC over Tailscale, a private network between your own devices. Install it and sign in.";
    body = (
      <>
        <Button
          variant="primary"
          icon="external"
          className="justify-center"
          onClick={() => openExternal(() => openLink(TAILSCALE_DOWNLOAD_URL))}
        >
          Get Tailscale
        </Button>
        {waiting}
      </>
    );
  } else if (tailscale.kind === "signedOut") {
    title = "Open Tailscale and sign in";
    text = "It is installed on this PC but not connected. Its icon is beside the Windows clock.";
    body = waiting;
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
  } else if (status.problem && busy) {
    text = "Starting phone access…";
  } else if (status.problem) {
    text = status.problem.text;
    body = settings;
  } else if (help) {
    title = "Set up Tailscale on your phone";
    text = "Scan this one first. It opens Tailscale's download page and works on any phone.";
    body = (
      <>
        <QrCode
          value={TAILSCALE_DOWNLOAD_URL}
          label="QR code that opens Tailscale's download page"
          size={190}
          className="self-center"
        />
        <ol className="flex list-decimal flex-col gap-1.5 pl-5 text-text-secondary">
          <li>Install Tailscale and sign in with the same account as on this PC</li>
          <li>Keep Use Tailscale DNS on in its settings</li>
          <li>Come back here and scan Central's code</li>
        </ol>
        <Button variant="primary" className="justify-center" onClick={() => setHelp(false)}>
          Show Central's code
        </Button>
      </>
    );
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
        <Button variant="ghost" size="sm" className="justify-center" onClick={() => setHelp(true)}>
          Phone can't open it?
        </Button>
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
        <div className="flex items-center justify-between gap-2">
          <h2 className="min-w-0 text-title text-text">{title}</h2>
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="settings"
            aria-label="Phone settings"
            className="-my-1 -mr-1.75"
            onClick={onOpenSettings}
          />
        </div>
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
