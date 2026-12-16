// The agent's browser tools (T-067) ask the hub to open the browser panel through this
// event. App mounts it for the whole run, so the request works while the panel is closed;
// the Tauri API and the panel load only when the first request arrives or the owner opens one.
// The browser opens in the chat whose agent asked (T-124), whichever chat is in front.
import { useEffect } from "react";
import { openArtifact } from "./store";

export function useBrowserOpenRequests() {
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    let off: (() => void) | undefined;
    let gone = false;
    void import("./api").then(({ artifactsApi }) =>
      artifactsApi
        .onBrowserOpen((url, owner) => {
          // The core always names the chat; an older build's request without one is ignored
          // rather than guessed (T-124).
          if (!owner) return;
          openArtifact(url ? { kind: "browser", root: "", url } : { kind: "browser", root: "" }, "agent", owner);
        })
        .then((un) => (gone ? un() : (off = un))),
    );
    return () => {
      gone = true;
      off?.();
    };
  }, []);
}
