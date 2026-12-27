// Web Push without a library: encrypts a message for one phone (RFC 8291, aes128gcm) and signs the
// request with this server's own key (VAPID, RFC 8292). Used by server.mjs. Written out by hand so
// the Rust core can follow the same steps later without a push service of our own (T-187).
import crypto from "node:crypto";

const b64 = (buf) => Buffer.from(buf).toString("base64url");
const unb64 = (s) => Buffer.from(s, "base64url");
const hkdf = (salt, ikm, info, len) => Buffer.from(crypto.hkdfSync("sha256", ikm, salt, info, len));

/** A fresh signing key. `publicKey` is what the phone's browser subscribes with. */
export function createVapidKeys() {
  const { privateKey, publicKey } = crypto.generateKeyPairSync("ec", { namedCurve: "P-256" });
  const jwk = publicKey.export({ format: "jwk" });
  return { privateKey, publicKey: b64(Buffer.concat([Buffer.from([4]), unb64(jwk.x), unb64(jwk.y)])) };
}

/** Encrypts `text` for one subscription. `fixed` (salt, private key) is only for the RFC's test values. */
export function encrypt(text, keys, fixed = {}) {
  const phoneKey = unb64(keys.p256dh);
  const own = crypto.createECDH("prime256v1");
  if (fixed.privateKey) own.setPrivateKey(unb64(fixed.privateKey));
  else own.generateKeys();
  const ownKey = own.getPublicKey();
  const salt = fixed.salt ? unb64(fixed.salt) : crypto.randomBytes(16);

  const info = Buffer.concat([Buffer.from("WebPush: info\0"), phoneKey, ownKey]);
  const ikm = hkdf(unb64(keys.auth), own.computeSecret(phoneKey), info, 32);
  const key = hkdf(salt, ikm, "Content-Encoding: aes128gcm\0", 16);
  const nonce = hkdf(salt, ikm, "Content-Encoding: nonce\0", 12);

  const cipher = crypto.createCipheriv("aes-128-gcm", key, nonce);
  const body = Buffer.concat([cipher.update(text), cipher.update(Buffer.from([2])), cipher.final(), cipher.getAuthTag()]);
  const recordSize = Buffer.alloc(4);
  recordSize.writeUInt32BE(4096);
  return Buffer.concat([salt, recordSize, Buffer.from([ownKey.length]), ownKey, body]);
}

// The push services of Chrome, Safari, Firefox and Edge. The address comes from the phone, so
// anything else is refused: this server must not be talked into calling other hosts.
const SERVICES = [
  /^fcm\.googleapis\.com$/,
  /(^|\.)push\.apple\.com$/,
  /(^|\.)push\.services\.mozilla\.com$/,
  /(^|\.)notify\.windows\.com$/,
];

export function isPushService(endpoint) {
  try {
    const url = new URL(endpoint);
    return url.protocol === "https:" && !url.port && SERVICES.some((s) => s.test(url.hostname));
  } catch {
    return false;
  }
}

/** Sends `message` to one phone and returns the push service's HTTP status (201 is accepted). */
export async function sendPush(subscription, message, vapid, { topic } = {}) {
  if (!isPushService(subscription.endpoint)) throw new Error("Not a known push service");
  const claims = {
    aud: new URL(subscription.endpoint).origin,
    exp: Math.floor(Date.now() / 1000) + 12 * 3600,
    sub: "mailto:phone-test@example.com",
  };
  const unsigned = `${b64(JSON.stringify({ typ: "JWT", alg: "ES256" }))}.${b64(JSON.stringify(claims))}`;
  const signature = crypto.sign("sha256", Buffer.from(unsigned), { key: vapid.privateKey, dsaEncoding: "ieee-p1363" });
  const res = await fetch(subscription.endpoint, {
    method: "POST",
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
    headers: {
      Authorization: `vapid t=${unsigned}.${b64(signature)}, k=${vapid.publicKey}`,
      "Content-Encoding": "aes128gcm",
      "Content-Type": "application/octet-stream",
      TTL: "300",
      Urgency: "high",
      ...(topic ? { Topic: topic } : {}),
    },
    body: encrypt(JSON.stringify(message), subscription.keys),
  });
  return { status: res.status, detail: res.ok ? "" : (await res.text()).slice(0, 200) };
}
