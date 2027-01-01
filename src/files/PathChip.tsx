// A file name inside a sentence, in the link colour with a file icon so it reads as clickable
// (T-220), with a small menu (T-089): Open, Show in folder, Copy path. Whether the file exists is asked only when the menu
// opens, so a long reply costs nothing. A name the folder doesn't have still offers Copy path.
import { createContext, useContext, useState, type ReactNode } from "react";
import { Icon } from "../ui/icons";
import { Menu, MenuItem, MenuNote, type MenuTriggerProps } from "../ui/Menu";
import { useToast } from "../ui/Toast";
import type { FileProbe } from "./api";
import { files } from "./client";
import { openFile, openFileSource } from "./open";
import { useChatFolder } from "./folderContext";
import { fileKind, looksLikePath, splitPosition } from "./paths";

const CHIP =
  "cursor-pointer rounded-sm px-0.5 py-px text-left font-mono text-[0.82em] break-all whitespace-normal text-link underline-offset-2 hover:underline";

/** Whether inline code reads as a file name worth a menu. */
export const isPathText = (text: string) => looksLikePath(splitPosition(text.trim()).path);

export function PathChip({ root, text }: { root: string; text: string }) {
  const toast = useToast();
  const shown = text.trim();
  const { path, line } = splitPosition(shown);
  const [probe, setProbe] = useState<FileProbe | null>(null);
  const [asked, setAsked] = useState(false);
  const here = probe?.state === "file" || probe?.state === "dir";
  const rel = probe?.rel ?? null;
  // A path the agent wrote in full (drive, share or leading slash) or one that leaves the folder is copied as
  // written; anything else is the folder plus the path inside it.
  const asWritten = /^([a-zA-Z]:|\\\\|\/)/.test(path) || /(^|[\\/])\.\.([\\/]|$)/.test(path);
  const full = asWritten
    ? path
    : `${root.replace(/[\\/]+$/, "")}\\${(rel ?? path).replace(/^\.?[\\/]+/, "").replace(/\//g, "\\")}`;
  return (
    <Menu
      label={`File ${path}`}
      placement="bottom-start"
      width={236}
      onOpen={() => {
        setAsked(true);
        files
          .probe(root, [path])
          .then((r) => setProbe(r[0] ?? null))
          .catch(() => setProbe(null));
      }}
      trigger={(trigger: MenuTriggerProps) => (
        <button type="button" {...trigger} data-phone="small" data-find-unit="" className={CHIP} title={path}>
          <Icon name="file" size={13} className="-mt-0.5 mr-1 inline-block align-middle" />
          {path}
          {shown.length > path.length && <span className="text-text-tertiary">{shown.slice(path.length)}</span>}
        </button>
      )}
    >
      {asked && probe && !here && (
        <MenuNote>
          {probe.state === "missing" ? "Not found in this chat's folder." : (probe.reason ?? "Can't be opened.")}
        </MenuNote>
      )}
      {probe?.state === "file" && rel && fileKind(rel) === "html" && !line ? (
        <>
          <MenuItem icon="globe" onSelect={() => openFile(root, rel, line, probe.size)}>
            Open in browser
          </MenuItem>
          <MenuItem icon="code" onSelect={() => openFileSource(root, rel, line, probe.size)}>
            Edit source
          </MenuItem>
        </>
      ) : (
        probe?.state === "file" &&
        rel && (
          <MenuItem icon="eye" onSelect={() => openFile(root, rel, line, probe.size)}>
            Open
          </MenuItem>
        )
      )}
      <MenuItem
        icon="folder"
        disabled={!here || !rel}
        onSelect={() =>
          void files
            .reveal(root, rel ?? path)
            .catch(() => toast.show({ tone: "danger", message: "Windows couldn't show the file." }))
        }
      >
        Show in folder
      </MenuItem>
      <MenuItem
        icon="copy"
        onSelect={() =>
          void navigator.clipboard
            ?.writeText(full)
            .then(() => toast.show({ tone: "success", message: "Path copied" }))
            .catch(() =>
              toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." }),
            )
        }
      >
        Copy path
      </MenuItem>
    </Menu>
  );
}

/** Inline code in a reply: a file name in a chat folder gets the menu, anything else is a shaded chip in
 * the code colour. Inside a link it takes the link's colour, since a click follows the link. */
export function InlineCode({ children }: { children?: ReactNode }) {
  const root = useChatFolder();
  const inLink = useContext(InLink);
  const text =
    typeof children === "string"
      ? children
      : Array.isArray(children) && children.every((c) => typeof c === "string")
        ? children.join("")
        : null;
  if (root && !inLink && text && isPathText(text)) return <PathChip root={root} text={text} />;
  return (
    <code
      className={`rounded-sm bg-surface-raised px-1.5 py-px font-mono text-[0.82em] ${inLink ? "text-link" : "text-syntax-number"}`}
    >
      {children}
    </code>
  );
}

/** Set by a link: a chip must not nest its button inside the link's anchor. */
export const InLink = createContext(false);
