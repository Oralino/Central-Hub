import { TOP_ROW } from "./composer/fitRow";
// The folder button of a chat's message box (T-089): the folder's name, its full path in a tooltip,
// and a menu of what can be done with the folder, as in the Claude desktop app. The GitHub row
// shows only when the folder's origin is on github.com.
import { useEffect, useState } from "react";
import { api as artifactApi } from "../artifacts/client";
import { openArtifact } from "../artifacts/store";
import { Menu, MenuButton, MenuItem, MenuSeparator } from "../ui/Menu";
import { useToast } from "../ui/Toast";

export function ChatFolderMenu({ folder, label }: { folder: string; label: string }) {
  const toast = useToast();
  const [repo, setRepo] = useState<string | null>(null);
  const name = folder.split(/[\\/]/).filter(Boolean).pop() ?? folder;
  useEffect(() => {
    let alive = true;
    setRepo(null);
    artifactApi
      .repoUrl(folder)
      .then((url) => alive && setRepo(url))
      .catch(() => alive && setRepo(null));
    return () => {
      alive = false;
    };
  }, [folder]);
  const fail = (what: string) => (e: unknown) =>
    toast.show({ tone: "danger", message: `${what}: ${e instanceof Error ? e.message : String(e)}` });
  return (
    <Menu
      label={label}
      placement="top-start"
      width={248}
      trigger={(trigger) => (
        <MenuButton
          trigger={trigger}
          icon="folder"
          size="sm"
          tooltip={`${label} ${folder}`}
          aria-label={`${label}: ${name}`}
          fit={{ iconAt: TOP_ROW.folderIcon, name: true }}
        >
          {name}
        </MenuButton>
      )}
    >
      <MenuItem
        icon="folder"
        onSelect={() => void artifactApi.openExternal(folder, null).catch(fail("Couldn't show the folder"))}
      >
        Show in Explorer
      </MenuItem>
      {repo && (
        <MenuItem
          icon="external"
          onSelect={() => void artifactApi.openRepo(folder).catch(fail("Couldn't open GitHub"))}
        >
          Open repository on GitHub
        </MenuItem>
      )}
      <MenuSeparator />
      <MenuItem
        icon="copy"
        onSelect={() =>
          void navigator.clipboard
            ?.writeText(folder)
            .then(() => toast.show({ tone: "success", message: "Path copied" }))
            .catch(fail("Couldn't copy"))
        }
      >
        Copy path
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon="terminal" onSelect={() => openArtifact({ kind: "terminal", root: folder })}>
        Open in terminal pane
      </MenuItem>
    </Menu>
  );
}
