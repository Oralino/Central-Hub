// Chrome's offer to install the page as an app (T-192). It comes once, at any moment after the page
// loads, so main.tsx listens from the start and InstallScreen uses it. Firefox and Safari have none.
import { useSyncExternalStore } from "react";

interface InstallOffer extends Event {
  prompt(): Promise<{ outcome: "accepted" | "dismissed" }>;
}

let offer: InstallOffer | null = null;
const listeners = new Set<() => void>();

function set(next: InstallOffer | null): void {
  offer = next;
  listeners.forEach((l) => l());
}

export function listenForInstallOffer(): void {
  window.addEventListener("beforeinstallprompt", (e) => {
    // Shown by the Install button, not by Chrome's own bar.
    e.preventDefault();
    set(e as InstallOffer);
  });
}

export function useInstallOffer(): InstallOffer | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => offer,
  );
}

/** Asks the owner to install; true when they did. An offer works once. */
export async function install(current: InstallOffer): Promise<boolean> {
  set(null);
  return (await current.prompt()).outcome === "accepted";
}
