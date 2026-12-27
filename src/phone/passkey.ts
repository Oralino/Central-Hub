// WebAuthn passkey setup and verification for the phone app (T-188), plus device helpers.
// Used by ConfirmSheet, MoreScreen and PairScreen; signs PC challenges with ES256 (-7) only.
import type { ConfirmChallenge, PasskeyProof } from "./transport";

/** Encodes raw bytes as unpadded base64url, matching the PC contract. */
export function toBase64Url(buf: ArrayBuffer | Uint8Array): string {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Decodes an unpadded base64url string into a fresh Uint8Array backed by an ArrayBuffer. */
export function fromBase64Url(value: string): Uint8Array<ArrayBuffer> {
  const padded = value.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (value.length % 4)) % 4);
  const binary = atob(padded);
  const out = new Uint8Array(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

/** True on iPhone, iPad or iPod (including iPadOS Safari reporting as Mac with touch). */
export function isAppleDevice(): boolean {
  const ua = navigator.userAgent;
  return /iPhone|iPad|iPod/.test(ua) || (/Mac/.test(ua) && navigator.maxTouchPoints > 1);
}

/** True when opened from the home screen in standalone mode rather than a browser tab. */
export function isInstalledApp(): boolean {
  const nav = navigator as Navigator & { standalone?: boolean };
  return window.matchMedia("(display-mode: standalone)").matches || nav.standalone === true;
}

/** Device-appropriate biometric label: Face ID on Apple devices, fingerprint elsewhere. */
export function unlockLabel(): string {
  return isAppleDevice() ? "Face ID" : "fingerprint";
}

/** Prefilled device name for the pairing screen based on the browser user agent. */
export function defaultDeviceName(): string {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  if (/Android/.test(ua)) return "Android phone";
  return "This phone";
}

function mapCredentialError(err: unknown): Error {
  if (err instanceof DOMException && (err.name === "NotAllowedError" || err.name === "AbortError")) {
    return new Error("Not confirmed, nothing changed");
  }
  if (err instanceof Error) return err;
  return new Error(String(err));
}

async function postJson<T>(path: string, body: Record<string, unknown>): Promise<{ status: number; data: T }> {
  const res = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    credentials: "same-origin",
    body: JSON.stringify(body),
  });
  const data = (await res.json().catch(() => ({}))) as T;
  return { status: res.status, data };
}

/**
 * Signs a server-issued challenge with the phone's platform passkey and returns the proof object.
 * Called by ConfirmSheet on 428 invoke challenges and by setUpPasskey when replacing a passkey.
 */
export async function makePasskeyProof(challenge: string, credentialId?: string | null): Promise<PasskeyProof> {
  if (!window.PublicKeyCredential || !navigator.credentials?.get) {
    throw new Error("This browser does not support passkeys.");
  }
  let cred: Credential | null;
  try {
    cred = await navigator.credentials.get({
      publicKey: {
        challenge: fromBase64Url(challenge),
        ...(credentialId ? { allowCredentials: [{ type: "public-key", id: fromBase64Url(credentialId) }] } : {}),
        userVerification: "required",
      },
    });
  } catch (err) {
    throw mapCredentialError(err);
  }
  if (!(cred instanceof PublicKeyCredential) || !(cred.response instanceof AuthenticatorAssertionResponse)) {
    throw new Error("Not confirmed, nothing changed");
  }
  return {
    challenge,
    id: cred.id,
    clientData: toBase64Url(cred.response.clientDataJSON),
    authData: toBase64Url(cred.response.authenticatorData),
    signature: toBase64Url(cred.response.signature),
  };
}

interface PasskeyStartResponse {
  challenge?: string;
  userId?: string;
  credentialId?: string | null;
  error?: string;
}

interface PasskeyFinishResponse {
  confirm?: ConfirmChallenge;
  error?: string;
}

/**
 * Registers a new ES256 (-7) platform passkey with the PC via /phone/api/passkey/start and finish.
 * If the PC already holds a passkey and returns 428 on finish, signs the replacement challenge once.
 */
export async function setUpPasskey(phoneName?: string): Promise<void> {
  if (!window.PublicKeyCredential || !navigator.credentials?.create) {
    throw new Error("This browser does not support passkeys.");
  }
  const start = await postJson<PasskeyStartResponse>("/phone/api/passkey/start", {});
  if (start.status !== 200 || !start.data.challenge || !start.data.userId) {
    throw new Error(start.data.error ?? "Could not start passkey setup.");
  }

  let userIdBytes: Uint8Array<ArrayBuffer>;
  try {
    userIdBytes = fromBase64Url(start.data.userId);
  } catch {
    const encoded = new TextEncoder().encode(start.data.userId);
    userIdBytes = new Uint8Array(new ArrayBuffer(encoded.length));
    userIdBytes.set(encoded);
  }

  const label = phoneName?.trim() || "Central phone";
  let cred: Credential | null;
  try {
    cred = await navigator.credentials.create({
      publicKey: {
        challenge: fromBase64Url(start.data.challenge),
        rp: { name: "Central" },
        user: { id: userIdBytes, name: label, displayName: label },
        pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        authenticatorSelection: {
          authenticatorAttachment: "platform",
          residentKey: "preferred",
          userVerification: "required",
        },
      },
    });
  } catch (err) {
    throw mapCredentialError(err);
  }

  if (!(cred instanceof PublicKeyCredential) || !(cred.response instanceof AuthenticatorAttestationResponse)) {
    throw new Error("Not confirmed, nothing changed");
  }
  const publicKey = cred.response.getPublicKey?.();
  if (!publicKey) {
    throw new Error("This phone cannot share the passkey public key.");
  }

  const finishBody = {
    id: cred.id,
    clientData: toBase64Url(cred.response.clientDataJSON),
    publicKey: toBase64Url(publicKey),
  };
  const first = await postJson<PasskeyFinishResponse>("/phone/api/passkey/finish", finishBody);
  if (first.status === 200) return;

  if (first.status === 428 && first.data.confirm?.challenge) {
    const proof = await makePasskeyProof(
      first.data.confirm.challenge,
      first.data.confirm.credentialId ?? start.data.credentialId ?? null,
    );
    const second = await postJson<PasskeyFinishResponse>("/phone/api/passkey/finish", { ...finishBody, proof });
    if (second.status === 200) return;
    throw new Error(second.data.error ?? "Could not replace passkey.");
  }

  throw new Error(first.data.error ?? "Could not save passkey.");
}
