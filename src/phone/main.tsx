// Entry point for phone.html (T-188). Probes /phone/api/session and installs the HTTP/SSE
// transport BEFORE dynamically importing PhoneApp so client.ts files see __TAURI_INTERNALS__
// when talking to a PC, or fall back to dev mocks under plain `npm run dev`.
import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "@fontsource/newsreader/400.css";
import "../styles.css";
import "./phone.css";
import {
  refreshSession,
  setSessionDevPreview,
  setSessionFromServer,
  setSessionOnline,
  setSessionUnpaired,
  type ServerSession,
} from "./session";
import { getPhoneTransport, installPhoneTransport } from "./transport";

/** Probes GET /phone/api/session; returns parsed session JSON or null when no PC backend answered. */
async function probeSession(): Promise<ServerSession | null> {
  try {
    const res = await fetch("/phone/api/session", { credentials: "same-origin" });
    const contentType = res.headers.get("content-type") ?? "";
    if (!res.ok || !contentType.includes("application/json")) return null;
    const data = (await res.json()) as Partial<ServerSession>;
    if (typeof data?.paired !== "boolean") return null;
    return data as ServerSession;
  } catch {
    return null;
  }
}

/**
 * Keeps the store in step with the connection. A dropped one also asks the PC whether this phone is
 * still paired: a removed phone's stream just ends, which looks the same as the PC being off.
 */
function onOnline(online: boolean): void {
  setSessionOnline(online);
  if (online) return;
  refreshSession()
    .then((s) => {
      if (s.status === "unpaired") getPhoneTransport()?.disconnect();
      else setSessionOnline(false);
    })
    .catch(() => {});
}

/** The phone test (T-187) may have left its background worker on this address; it cuts the event stream. */
async function removeTestWorker(): Promise<void> {
  const found = (await navigator.serviceWorker?.getRegistrations().catch(() => [])) ?? [];
  if (found.length === 0) return;
  const controlled = Boolean(navigator.serviceWorker.controller);
  await Promise.all(found.map((r) => r.unregister()));
  if (controlled) window.location.reload();
}

async function bootstrap(): Promise<void> {
  await removeTestWorker();
  const initial = await probeSession();

  if (initial !== null) {
    const transport = installPhoneTransport({
      onOnline,
      onUnpaired: () => {
        getPhoneTransport()?.disconnect();
        setSessionUnpaired();
      },
    });
    setSessionFromServer(initial);
    if (initial.paired) transport.connect();
  } else if (import.meta.env.DEV) {
    // Plain `npm run dev` without a PC side: leave __TAURI_INTERNALS__ unset so devMock files load.
    const pairRequested = window.location.hash.startsWith("#pair=");
    setSessionDevPreview(!pairRequested);
  } else {
    installPhoneTransport({
      onOnline,
      onUnpaired: () => {
        getPhoneTransport()?.disconnect();
        setSessionUnpaired();
      },
    });
    // Retry session check if the PC was offline on initial load.
    const retry = window.setInterval(() => {
      refreshSession()
        .then((s) => {
          window.clearInterval(retry);
          if (s.status === "paired") getPhoneTransport()?.connect();
        })
        .catch(() => {});
    }, 3_000);
  }

  const { default: PhoneApp } = await import("./PhoneApp");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <PhoneApp />
    </React.StrictMode>,
  );
}

void bootstrap();
