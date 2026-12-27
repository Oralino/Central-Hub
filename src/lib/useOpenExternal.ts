// Opens something outside Central and says so when Windows can't. For buttons such as "Open in
// browser", which would else do nothing visible on a failure.
import { useCallback } from "react";
import { useToast } from "../ui";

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
