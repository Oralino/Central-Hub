// Opens something outside Central and says so when Windows can't. For buttons such as "Open in
// browser", which would else do nothing visible on a failure.
import { useCallback } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useToast } from "../ui/Toast";

/** Opens a web or mail address outside the app; anything else is ignored. */
export async function openLink(url: string | undefined): Promise<void> {
  if (!url || !/^(https?:|mailto:)/i.test(url)) return;
  if ("__TAURI_INTERNALS__" in window) await openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}

/** Returns a function that runs `open` and shows a toast when it fails. */
export function useOpenExternal(): (open: () => Promise<unknown>) => void {
  const toast = useToast();
  return useCallback(
    (open) =>
      void open().catch((e: unknown) =>
        toast.show({ tone: "danger", message: `Couldn't open it: ${e instanceof Error ? e.message : String(e)}` }),
      ),
    [toast],
  );
}
