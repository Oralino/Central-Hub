// Pairing screen for the phone web app (T-188). Reads #pair=CODE from the hash, prefills a
// device name and guides iPhone Safari users to Add to Home Screen before spending the code.
import { useEffect, useState, type FormEvent } from "react";
import { Button, Callout, Card, FormField, Icon, LogoMark } from "../ui";
import { defaultDeviceName, isAppleDevice, isInstalledApp } from "./passkey";
import { pairPhone } from "./session";

/** Extracts an 8-character pairing code from a #pair=CODE hash, or returns an empty string. */
function readHashPairCode(): string {
  const match = window.location.hash.match(/^#pair=([A-Za-z0-9-]+)/i);
  return match ? match[1].replace(/-/g, "").toUpperCase() : "";
}

/** Pairing view shown when GET /phone/api/session reports paired: false. */
export function PairScreen() {
  const [code, setCode] = useState(() => readHashPairCode());
  const [name, setName] = useState(() => defaultDeviceName());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const needsInstallFirst = isAppleDevice() && !isInstalledApp();

  useEffect(() => {
    const onHash = () => {
      const fromHash = readHashPairCode();
      if (fromHash) setCode(fromHash);
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (needsInstallFirst || busy) return;
    const cleanCode = code.replace(/[\s-]+/g, "").toUpperCase();
    const cleanName = name.trim() || defaultDeviceName();
    if (!cleanCode) {
      setError("Enter the 8-character pairing code shown on your PC.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await pairPhone(cleanCode, cleanName);
      window.location.replace("#/install");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-full flex-col justify-center gap-6 px-4 py-8">
      <div className="flex flex-col items-center gap-3 text-center">
        <LogoMark size={36} />
        <div className="flex flex-col gap-1">
          <h1 className="text-xl font-semibold text-text">
            {needsInstallFirst ? "Add Central to your home screen" : "Pair with Central"}
          </h1>
          <p className="text-sm text-text-muted">
            {needsInstallFirst
              ? "Do this first. The code is used inside the app."
              : "Connect this phone to Central on your PC over Tailscale."}
          </p>
        </div>
      </div>

      {needsInstallFirst ? (
        <Card className="flex flex-col gap-4 p-4">
          <Callout tone="warning">
            Safari and the Home Screen app keep separate storage, so pairing here would use up the code before you
            install.
          </Callout>
          <ol className="flex flex-col gap-2 text-sm text-text-secondary">
            <li className="flex items-start gap-2">
              <Icon name="external" size={16} className="mt-0.5 shrink-0 text-text-muted" />
              <span>1. In Safari, tap Share, then tap Add to Home Screen.</span>
            </li>
            <li className="flex items-start gap-2">
              <Icon name="phone" size={16} className="mt-0.5 shrink-0 text-text-muted" />
              <span>2. Open Central from your Home Screen.</span>
            </li>
            <li className="flex items-start gap-2">
              <Icon name="key" size={16} className="mt-0.5 shrink-0 text-text-muted" />
              <span>3. Enter the pairing code shown in Central on your PC.</span>
            </li>
          </ol>
          {code && (
            <div className="flex flex-col gap-1 rounded-md border border-line bg-surface-sunk px-3 py-2.5">
              <span className="text-xs text-text-muted">Pairing code from link (not used yet)</span>
              <span className="font-mono text-base tracking-widest text-text select-all">{code}</span>
            </div>
          )}
        </Card>
      ) : (
        <Card className="p-4">
          <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-4" noValidate>
            <FormField label="Pairing code" hint="8 characters from Central on your PC">
              {(control) => (
                <input
                  {...control}
                  value={code}
                  onChange={(e) => setCode(e.target.value.toUpperCase())}
                  autoComplete="one-time-code"
                  autoCapitalize="characters"
                  autoCorrect="off"
                  spellCheck={false}
                  maxLength={12}
                  placeholder="ABCD2345"
                  className="h-11 w-full rounded-lg border border-line-strong bg-surface-sunk px-3 font-mono text-base tracking-widest text-text uppercase outline-none placeholder:text-text-muted focus:border-accent focus:shadow-focus"
                />
              )}
            </FormField>

            <FormField label="Phone name" hint="Shown in Central's paired phones list">
              {(control) => (
                <input
                  {...control}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  maxLength={60}
                  placeholder="This phone"
                  className="h-11 w-full rounded-lg border border-line-strong bg-surface-sunk px-3 text-base text-text outline-none placeholder:text-text-muted focus:border-accent focus:shadow-focus"
                />
              )}
            </FormField>

            {error && <Callout tone="danger">{error}</Callout>}

            <Button type="submit" variant="primary" size="touch" busy={busy} className="w-full justify-center">
              Pair this phone
            </Button>
          </form>
        </Card>
      )}
    </div>
  );
}
