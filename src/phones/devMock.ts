// Browser preview mock for Settings > Phones (npm run dev). Supports all four mockup states via
// `?phones=off|pairing|on|problem` (default `off`), and `not-installed` or `signed-out`, where Tailscale
// connects by itself after 8 s and mutates in-memory state when buttons are
// clicked, emitting `phone-changed` notifications just like the Rust backend.
import type { PairingCode, PhoneRow, PhoneStatus, Problem, TailscaleState } from "./api";

const MOCK_HOST = "desktop-example.tail1234.ts.net";
const MOCK_ADDRESS = `https://${MOCK_HOST}`;
const CODE_ALPHABET = "ABCDEFGHJKMNPQRSTVWXYZ23456789";

interface MockState {
  enabled: boolean;
  address: string | null;
  problem: Problem | null;
  confirm: boolean;
  phones: PhoneRow[];
  pairingCode: string | null;
  pairingUntilMs: number;
  tailscale: TailscaleState;
}

const listeners = new Set<() => void>();

function initialState(): MockState {
  const mode = typeof window !== "undefined" ? new URLSearchParams(window.location.search).get("phones") : null;
  const now = Date.now();
  const galaxy: PhoneRow = {
    id: "mock-phone-1",
    name: "Galaxy S25 Ultra",
    addedMs: now - 2 * 3_600_000,
    lastUsedMs: now - 2 * 60_000,
    hasPasskey: true,
  };
  const ipad: PhoneRow = {
    id: "mock-phone-2",
    name: "iPad",
    addedMs: now - 7 * 86_400_000,
    lastUsedMs: now - 3 * 86_400_000,
    hasPasskey: false,
  };
  const tailscale: TailscaleState = { kind: "ready", name: MOCK_HOST };

  switch (mode) {
    case "pairing":
      return {
        enabled: true,
        address: MOCK_ADDRESS,
        problem: null,
        confirm: true,
        phones: [],
        pairingCode: "K7QM4RXD",
        pairingUntilMs: now + 581_000,
        tailscale,
      };
    case "on":
      return {
        enabled: true,
        address: MOCK_ADDRESS,
        problem: null,
        confirm: true,
        phones: [galaxy, ipad],
        pairingCode: null,
        pairingUntilMs: 0,
        tailscale,
      };
    case "problem":
      return {
        enabled: true,
        address: null,
        problem: {
          text: "Tailscale has to allow sharing on your network first.",
          link: "https://login.tailscale.com/f/serve?node=example",
        },
        confirm: true,
        phones: [galaxy],
        pairingCode: null,
        pairingUntilMs: 0,
        tailscale,
      };
    case "not-installed":
    case "signed-out":
      return {
        enabled: true,
        address: mode === "signed-out" ? MOCK_ADDRESS : null,
        problem:
          mode === "signed-out"
            ? null
            : { text: "Tailscale isn't installed on this PC. Install it and sign in.", link: null },
        confirm: true,
        phones: [],
        pairingCode: null,
        pairingUntilMs: 0,
        tailscale: { kind: mode === "signed-out" ? "signedOut" : "notInstalled" },
      };
    default:
      return {
        enabled: false,
        address: null,
        problem: null,
        confirm: true,
        phones: [],
        pairingCode: null,
        pairingUntilMs: 0,
        tailscale,
      };
  }
}

const state: MockState = initialState();
if (state.tailscale.kind !== "ready") setTimeout(() => (state.tailscale = { kind: "ready", name: MOCK_HOST }), 8_000);

function emitChanged(): void {
  for (const listener of listeners) listener();
}

function generateMockCode(): string {
  let out = "";
  for (let i = 0; i < 8; i += 1) {
    out += CODE_ALPHABET[Math.floor(Math.random() * CODE_ALPHABET.length)];
  }
  return out;
}

function currentPairing(): PairingCode | null {
  if (!state.address || !state.pairingCode) return null;
  const secondsLeft = Math.floor((state.pairingUntilMs - Date.now()) / 1000);
  if (secondsLeft <= 0) {
    state.pairingCode = null;
    state.pairingUntilMs = 0;
    return null;
  }
  return {
    code: state.pairingCode,
    link: `${state.address}/#pair=${state.pairingCode}`,
    secondsLeft,
  };
}

export async function phoneStatus(): Promise<PhoneStatus> {
  return {
    enabled: state.enabled,
    address: state.address,
    problem: state.problem ? { ...state.problem } : null,
    confirm: state.confirm,
    phones: state.phones.map((p) => ({ ...p })),
    pairing: currentPairing(),
  };
}

export async function phoneTailscale(): Promise<TailscaleState> {
  return state.tailscale.kind === "ready" ? { ...state.tailscale } : { kind: state.tailscale.kind };
}

export async function phoneSetEnabled(on: boolean): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 150));
  state.enabled = on;
  state.pairingCode = null;
  state.pairingUntilMs = 0;
  if (on) {
    state.problem = null;
    state.address = MOCK_ADDRESS;
  } else {
    state.problem = null;
    state.address = null;
  }
  emitChanged();
}

export async function phoneStartPairing(): Promise<void> {
  if (!state.enabled || !state.address) {
    throw new Error("Turn on phone access first.");
  }
  state.pairingCode = generateMockCode();
  state.pairingUntilMs = Date.now() + 600_000;
  emitChanged();
}

export async function phoneStopPairing(): Promise<void> {
  state.pairingCode = null;
  state.pairingUntilMs = 0;
  emitChanged();
}

export async function phoneRemove(id: string): Promise<void> {
  state.phones = state.phones.filter((p) => p.id !== id);
  emitChanged();
}

export async function phoneSetConfirm(on: boolean): Promise<void> {
  state.confirm = on;
  emitChanged();
}

export async function onPhoneChanged(handler: () => void): Promise<() => void> {
  listeners.add(handler);
  return () => {
    listeners.delete(handler);
  };
}
