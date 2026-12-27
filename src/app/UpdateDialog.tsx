import { useUpdater } from "../updater/useUpdater";
import { ConfirmDialog } from "../ui";

/** Asks before an update's restart stops running jobs and chats. */
export function UpdateDialog({ updater }: { updater: ReturnType<typeof useUpdater> }) {
  return (
    <ConfirmDialog
      open={updater.confirmWork !== null}
      title={`Restart to install Central v${updater.snapshot.availableVersion ?? ""}?`}
      tone="danger"
      cancelLabel="Keep working"
      confirmLabel="Restart to update"
      busy={updater.installing}
      onCancel={updater.cancelConfirm}
      onConfirm={() => void updater.confirmInstall()}
    >
      {updater.confirmWork && (
        <p>
          {[
            updater.confirmWork.runningJobs > 0
              ? `${updater.confirmWork.runningJobs} build job${updater.confirmWork.runningJobs === 1 ? "" : "s"}`
              : null,
            updater.confirmWork.activeChats > 0
              ? `${updater.confirmWork.activeChats} chat${updater.confirmWork.activeChats === 1 ? "" : "s"}`
              : null,
          ]
            .filter(Boolean)
            .join(" and ")}{" "}
          {updater.confirmWork.runningJobs + updater.confirmWork.activeChats === 1 ? "is" : "are"} still running.
          Restarting now will stop active work and launch the installer.
        </p>
      )}
    </ConfirmDialog>
  );
}
