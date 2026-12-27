// Contract between Settings > Phones and the Rust `phone` module (src-tauri/src/phone/mod.rs).
// Mirrors PhoneStatus, PhoneRow, PairingCode, Problem and tailscale::State, plus the Tauri
// invoke wrappers and the "phone-changed" event listener.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Picks the right download for the PC or phone that opens it. */
export const TAILSCALE_DOWNLOAD_URL = "https://tailscale.com/download";

/** Why phone access is not working; `link` points to a Tailscale page where the owner can fix it. */
export interface Problem {
  text: string;
  link: string | null;
}

/** One paired phone shown in Settings > Phones. */
export interface PhoneRow {
  id: string;
  name: string;
  addedMs: number;
  lastUsedMs: number;
  hasPasskey: boolean;
}

/** Active ten-minute pairing code and QR link; never log or print `code` or `link`. */
export interface PairingCode {
  code: string;
  link: string;
  secondsLeft: number;
}

/** Full phone access snapshot returned by `phone_status`. */
export interface PhoneStatus {
  enabled: boolean;
  address: string | null;
  problem: Problem | null;
  confirm: boolean;
  phones: PhoneRow[];
  pairing: PairingCode | null;
}

/** Tailscale readiness on this PC, mirroring `tailscale::State`. */
export type TailscaleState = { kind: "notInstalled" } | { kind: "signedOut" } | { kind: "ready"; name: string };

export const phoneStatus = () => invoke<PhoneStatus>("phone_status");

export const phoneTailscale = () => invoke<TailscaleState>("phone_tailscale");

export const phoneSetEnabled = (on: boolean) => invoke<void>("phone_set_enabled", { on });

export const phoneStartPairing = () => invoke<void>("phone_start_pairing");

export const phoneStopPairing = () => invoke<void>("phone_stop_pairing");

export const phoneRemove = (id: string) => invoke<void>("phone_remove", { id });

export const phoneSetConfirm = (on: boolean) => invoke<void>("phone_set_confirm", { on });

export const onPhoneChanged = (handler: () => void): Promise<UnlistenFn> =>
  listen<void>("phone-changed", () => handler());
