// React state hook for the auto-updater (T-054): subscribes to Rust `updater-status`
// events, shows a one-shot toast when a verified update finishes downloading in the
// background, and guards `Restart to update` with a confirmation dialog if work is active.
import { useCallback, useEffect, useRef, useState } from "react";
import { useToast } from "../ui";
import { INITIAL_UPDATER_SNAPSHOT, type ActiveWorkSummary, type UpdaterSnapshot } from "./api";
import { api } from "./client";

export interface UpdaterController {
  snapshot: UpdaterSnapshot;
  /** True when the sidebar footer banner should be shown for the downloaded update. */
  showBanner: boolean;
  /** Non-null when active chats or build jobs require confirmation before restarting. */
  confirmWork: ActiveWorkSummary | null;
  installing: boolean;
  checkNow: () => Promise<void>;
  requestInstall: () => Promise<void>;
  confirmInstall: () => Promise<void>;
  cancelConfirm: () => void;
  dismissBanner: () => void;
}

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Could not complete update.";
}

/** Manages live updater state, one-shot ready notifications, and safe restart confirmation. */
export function useUpdater(): UpdaterController {
  const [snapshot, setSnapshot] = useState<UpdaterSnapshot>(INITIAL_UPDATER_SNAPSHOT);
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);
  const [confirmWork, setConfirmWork] = useState<ActiveWorkSummary | null>(null);
  const [installing, setInstalling] = useState(false);
  const toastedVersionRef = useRef<string | null>(null);
  const toast = useToast();

  const confirmInstall = useCallback(async () => {
    setInstalling(true);
    try {
      await api.installUpdate();
    } catch (e) {
      setInstalling(false);
      setConfirmWork(null);
      toast.show({ tone: "danger", message: errorMessage(e) });
    }
  }, [toast]);

  const requestInstall = useCallback(async () => {
    if (installing) return;
    try {
      const work = await api.getActiveWorkCounts();
      if (work.runningJobs > 0 || work.activeChats > 0) {
        setConfirmWork(work);
        return;
      }
    } catch {
      // If active-work lookup fails, proceed directly rather than blocking an explicit update.
    }
    await confirmInstall();
  }, [confirmInstall, installing]);

  const requestInstallRef = useRef(requestInstall);
  requestInstallRef.current = requestInstall;

  const applySnapshot = useCallback(
    (next: UpdaterSnapshot) => {
      setSnapshot(next);
      if (next.status === "installing") {
        setInstalling(true);
      } else if (next.status !== "ready") {
        setInstalling(false);
        setConfirmWork(null);
      }
      if (next.status === "ready" && next.availableVersion && toastedVersionRef.current !== next.availableVersion) {
        toastedVersionRef.current = next.availableVersion;
        toast.show({
          tone: "info",
          message: `Central Hub v${next.availableVersion} is ready to install.`,
          action: {
            label: "Restart to update",
            onClick: () => {
              void requestInstallRef.current();
            },
          },
        });
      }
    },
    [toast],
  );

  useEffect(() => {
    let alive = true;
    let sawLiveEvent = false;
    let unlisten: (() => void) | null = null;

    void (async () => {
      try {
        const fn = await api.listenUpdaterStatus((next) => {
          sawLiveEvent = true;
          if (alive) applySnapshot(next);
        });
        if (alive) unlisten = fn;
        else {
          fn();
          return;
        }
      } catch {
        // Ignore listener setup failure in non-Tauri environments.
      }
      try {
        const initial = await api.getUpdaterState();
        if (alive && !sawLiveEvent) applySnapshot(initial);
      } catch {
        // Initial defaults remain active if state lookup fails.
      }
    })();

    return () => {
      alive = false;
      unlisten?.();
    };
  }, [applySnapshot]);

  const checkNow = useCallback(async () => {
    try {
      const next = await api.checkForUpdate();
      applySnapshot(next);
    } catch (e) {
      toast.show({ tone: "danger", message: errorMessage(e) });
    }
  }, [applySnapshot, toast]);

  const showBanner =
    (snapshot.status === "ready" || snapshot.status === "installing") &&
    snapshot.availableVersion !== null &&
    dismissedVersion !== snapshot.availableVersion;

  const dismissBanner = useCallback(() => {
    if (snapshot.availableVersion) setDismissedVersion(snapshot.availableVersion);
  }, [snapshot.availableVersion]);

  const cancelConfirm = useCallback(() => {
    if (!installing) setConfirmWork(null);
  }, [installing]);

  return {
    snapshot,
    showBanner,
    confirmWork,
    installing,
    checkNow,
    requestInstall,
    confirmInstall,
    cancelConfirm,
    dismissBanner,
  };
}
