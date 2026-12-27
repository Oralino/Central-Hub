// More, This phone (T-188). Shows this phone's name, whether risky steps ask for
// fingerprint or Face ID, a passkey setup button, and Unpair with confirmation.
import { useEffect, useState } from "react";
import { Badge, Button, Callout, Card, Icon, SectionHeader, Toggle, useToast } from "../ui";
import { BottomSheet } from "./ConfirmSheet";
import { setUpPasskey, unlockLabel } from "./passkey";
import { pushProblem, readPush, testPush, turnOffPush, turnOnPush, type PushState } from "./push";
import { refreshSession, unpairPhone, useSession } from "./session";

/** Phone settings and connection details screen. */
export function PhoneScreen() {
  const session = useSession();
  const toast = useToast();
  const [passkeyBusy, setPasskeyBusy] = useState(false);
  const [unpairOpen, setUnpairOpen] = useState(false);
  const [unpairBusy, setUnpairBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const unlock = unlockLabel();

  const handleSetUpPasskey = async () => {
    if (passkeyBusy) return;
    setPasskeyBusy(true);
    setError(null);
    try {
      await setUpPasskey(session.name);
      await refreshSession();
      toast.show({
        tone: "success",
        message: `${unlock === "Face ID" ? "Face ID" : "Fingerprint"} is set up for this phone`,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPasskeyBusy(false);
    }
  };

  const handleUnpair = async () => {
    if (unpairBusy) return;
    setUnpairBusy(true);
    setError(null);
    try {
      await unpairPhone();
      setUnpairOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setUnpairBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-6">
      {error && <Callout tone="danger">{error}</Callout>}

      <section className="flex flex-col gap-3">
        <SectionHeader title="This phone" />
        <Card className="divide-y divide-line">
          <div className="flex items-center gap-3 p-3.5">
            <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-line bg-surface-raised text-text-secondary">
              <Icon name="phone" size={18} />
            </span>
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium text-text">{session.name || "This phone"}</div>
              <div className="text-xs text-text-muted">
                {session.version ? `Central ${session.version}` : "Paired with Central"}
              </div>
            </div>
            <Badge tone={session.online ? "success" : "warning"} dot={session.online ? "done" : "blocked"}>
              {session.online ? "Connected" : "Offline"}
            </Badge>
          </div>

          <div className="flex items-center justify-between gap-3 p-3.5">
            <div className="min-w-0 flex-1">
              <div className="text-sm text-text">{`Risky steps ask for ${unlock}`}</div>
              <div className="text-xs text-text-muted">Terminal, merges, deletes and settings</div>
            </div>
            <Badge tone={session.confirm ? "success" : "neutral"} icon={session.confirm ? "shield" : undefined}>
              {session.confirm ? "On" : "Off"}
            </Badge>
          </div>

          <div className="flex flex-col gap-3 p-3.5">
            <div className="flex items-center justify-between gap-3">
              <div className="min-w-0 flex-1">
                <div className="text-sm text-text">{unlock === "Face ID" ? "Face ID" : "Fingerprint"}</div>
                <div className="text-xs text-text-muted">
                  {session.passkey ? "Ready to confirm risky steps" : "Not set up on this phone yet"}
                </div>
              </div>
              <Badge tone={session.passkey ? "success" : "neutral"} icon={session.passkey ? "check" : undefined}>
                {session.passkey ? "Set up" : "Not set"}
              </Badge>
            </div>
            {!session.devPreview && (
              <Button
                size="touch"
                variant="secondary"
                busy={passkeyBusy}
                onClick={() => void handleSetUpPasskey()}
                className="w-full justify-center"
              >
                {session.passkey ? `Replace ${unlock}` : `Set up ${unlock}`}
              </Button>
            )}
          </div>
        </Card>
      </section>

      {!session.devPreview && <Notifications />}

      <section className="flex flex-col gap-3">
        <SectionHeader title="Connection" />
        <Button size="touch" variant="danger" onClick={() => setUnpairOpen(true)} className="w-full justify-center">
          Unpair this phone
        </Button>
      </section>

      <BottomSheet open={unpairOpen} title="Unpair this phone?" onClose={() => setUnpairOpen(false)} busy={unpairBusy}>
        <p className="text-sm text-text-secondary">
          This phone loses access to Central at once and has to be paired again with a new code from your PC.
        </p>
        <div className="mt-1 grid grid-cols-2 gap-2">
          <Button
            size="touch"
            variant="secondary"
            disabled={unpairBusy}
            onClick={() => setUnpairOpen(false)}
            data-autofocus
            className="justify-center"
          >
            Cancel
          </Button>
          <Button
            size="touch"
            variant="danger"
            busy={unpairBusy}
            onClick={() => void handleUnpair()}
            className="justify-center"
          >
            Unpair
          </Button>
        </div>
      </BottomSheet>
    </div>
  );
}

/** Turns this phone's notifications on and off. What is worth one is set in Settings, for the PC too. */
function Notifications() {
  const toast = useToast();
  const [state, setState] = useState<PushState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const problem = pushProblem();
  const on = Boolean(state?.on) && !problem;

  const read = () =>
    readPush()
      .then(setState)
      .catch((e: Error) => setError(e.message));
  useEffect(() => {
    void read();
  }, []);

  const run = async (work: () => Promise<unknown>, done?: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await work();
      if (done) toast.show({ tone: "success", message: done });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      await read();
      setBusy(false);
    }
  };

  return (
    <section className="flex flex-col gap-3">
      <SectionHeader title="Notifications" />
      {(problem ?? error) && <Callout tone="warning">{problem ?? error}</Callout>}
      <Card className="divide-y divide-line">
        <div className="flex items-center justify-between gap-3 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-sm text-text">Notify this phone</div>
            <div className="text-xs text-text-muted">
              When something needs you, finishes or fails while you're away from your PC
            </div>
          </div>
          <Toggle
            checked={on}
            disabled={busy || !state || Boolean(problem)}
            aria-label="Notify this phone"
            onChange={(next) => void run(() => (next ? turnOnPush(state?.progress ?? false) : turnOffPush()))}
          />
        </div>
        {on && (
          <>
            <div className="flex items-center justify-between gap-3 p-3.5">
              <div className="min-w-0 flex-1">
                <div className="text-sm text-text">Job progress</div>
                <div className="text-xs text-text-muted">One quiet notification per job that counts its tasks</div>
              </div>
              <Toggle
                checked={Boolean(state?.progress)}
                disabled={busy}
                aria-label="Job progress"
                onChange={(next) => void run(() => turnOnPush(next))}
              />
            </div>
            <div className="p-3.5">
              <Button
                size="touch"
                busy={busy}
                className="w-full justify-center"
                onClick={() => void run(testPush, "Sent. It should show in a moment")}
              >
                Send a test
              </Button>
            </div>
          </>
        )}
      </Card>
      <p className="text-xs text-text-muted">
        Android can hold notifications back while a phone has been lying still for a long time.
      </p>
    </section>
  );
}
