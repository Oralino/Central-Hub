import { TOP_ROW } from "./composer/fitRow";
// The branch button of the chat box (T-096, mockup approved 2026-12-13), right of the folder button:
// shows the branch the chat's folder is on and lets the owner switch or create one. Hidden when the
// folder is not a git repository. Switching with uncommitted changes asks first and can stash them;
// nothing is forced or discarded (src-tauri/src/chats/branches.rs). Disabled while a reply runs,
// because the files under a running agent must not change.
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { BranchInfo, BranchList, WorktreeSettings } from "../chats/api";
import { Button, Dialog, FormField, Icon, Tooltip, inputClass, useToast } from "../ui";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuSwitch } from "../ui/Menu";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The second line of a branch row: how it compares with the default branch. */
export function branchNote(b: BranchInfo, base: string | null, dirty: number): string {
  const parts: string[] = [];
  if (b.lockedBy) parts.push(`Checked out in ${b.lockedBy}`);
  else if (b.relation === "base") parts.push("Default branch");
  else if (b.relation === "ahead") parts.push(`${plural(b.ahead, "commit")} ahead of ${base ?? "default"}`);
  else if (b.relation === "merged") parts.push(`Merged into ${base ?? "default"}`);
  else if (b.relation === "same") parts.push(`Same as ${base ?? "default"}`);
  if (b.current && dirty > 0) parts.push(plural(dirty, "uncommitted change"));
  return parts.join(" · ");
}

const reason = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.");

/** The Worktree option of a new chat (T-101): owned by the chat view, which makes the worktree
 * when the first message is sent. `base` null means the folder's current branch. */
export interface WorktreeChoice {
  on: boolean;
  base: string | null;
  onToggle: () => void;
  onBase: (branch: string) => void;
}

export function BranchPicker({
  folder,
  disabled = false,
  refreshKey = 0,
  worktree,
}: {
  folder: string;
  /** True while a reply is running in this chat. */
  disabled?: boolean;
  /** Changes when something may have changed the repository (a reply finished): reads again. */
  refreshKey?: number;
  /** Only for a new chat, before its first message. */
  worktree?: WorktreeChoice;
}) {
  const toast = useToast();
  const [list, setList] = useState<BranchList | null>(null);
  const [query, setQuery] = useState("");
  const [confirmTo, setConfirmTo] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [createError, setCreateError] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [setupCmd, setSetupCmd] = useState("");
  const [settings, setSettings] = useState<WorktreeSettings | null>(null);
  const folderRef = useRef(folder);
  folderRef.current = folder;

  const load = useCallback(() => {
    const asked = folder;
    return (
      api
        .listBranches(asked)
        .then((l) => {
          if (folderRef.current === asked) setList(l);
        })
        // A failed read keeps the last list: the button and any open dialog stay where they are.
        .catch(() => undefined)
    );
  }, [folder]);
  // Another folder is another repository: forget the old list. A refresh keeps it until the new one arrives.
  useEffect(() => setList(null), [folder]);
  useEffect(() => {
    void load();
  }, [load, refreshKey]);

  if (!list?.isRepo) return null;
  const wtOn = !!worktree?.on;
  const wtBase = worktree?.base ?? list.current ?? list.base ?? "main";
  const name = wtOn ? `new worktree from ${wtBase}` : (list.current ?? "Detached HEAD");
  const dirty = list.dirtyCount;
  const label = wtOn
    ? `Worktree: a separate copy on a new branch from ${wtBase}`
    : dirty > 0
      ? `Branch: ${name}, ${plural(dirty, "uncommitted change")}`
      : `Branch: ${name}`;

  if (disabled) {
    // A disabled button gets no pointer events, so the hint sits on a wrapper: the owner can still
    // read the branch and why it can't be changed, even when the name has collapsed to its icon.
    return (
      <Tooltip content={`${label}. Wait for the reply to finish.`}>
        <span className="inline-flex">
          <Button
            variant="ghost"
            size="sm"
            icon="branch"
            disabled
            aria-label={`${label}. Wait for the reply to finish.`}
            className="min-w-0 shrink!"
            data-fit-btn=""
          >
            <span className="fit-name font-mono text-[12px]" data-fit-hide={TOP_ROW.branchIcon}>
              {name}
            </span>
            <span className="inline-flex shrink-0" data-fit-hide={TOP_ROW.branchIcon}>
              <Icon name="chev-d" size={12} className="text-text-muted" />
            </span>
          </Button>
        </span>
      </Tooltip>
    );
  }

  const doSwitch = (to: string, stash: boolean) => {
    const asked = folder;
    setBusy(true);
    api
      .switchBranch(asked, to, stash)
      .then((r) => {
        // The owner may have opened another folder while git worked: don't show this one's list there.
        if (folderRef.current === asked) setList(r.list);
        setConfirmTo(null);
        toast.show({
          tone: "success",
          message: r.stashed ? `Switched to ${to}. Your changes are in git stash.` : `Switched to ${to}`,
        });
      })
      .catch((e) => {
        setConfirmTo(null);
        toast.show({ tone: "danger", message: reason(e) });
        void load();
      })
      .finally(() => setBusy(false));
  };
  const pick = (b: BranchInfo) => {
    // With Worktree on, the list picks the start point: nothing is switched, and a branch
    // checked out elsewhere is fine to start from.
    if (worktree?.on) return worktree.onBase(b.name);
    if (b.current || b.lockedBy) return;
    if (dirty > 0) setConfirmTo(b.name);
    else doSwitch(b.name, false);
  };
  const create = () => {
    const n = newName.trim();
    if (!n) return;
    const asked = folder;
    setBusy(true);
    setCreateError(undefined);
    api
      .createBranch(asked, n)
      .then((l) => {
        if (folderRef.current === asked) setList(l);
        setCreating(false);
        toast.show({ tone: "success", message: `Created and switched to ${n}` });
      })
      .catch((e) => setCreateError(reason(e)))
      .finally(() => setBusy(false));
  };

  const q = query.trim().toLowerCase();
  const shown = list.branches.filter((b) => b.name.toLowerCase().includes(q));
  return (
    <>
      <Menu
        label="Branch"
        placement="top-start"
        width={340}
        trapTab
        onOpen={() => {
          setQuery("");
          void load();
        }}
        trigger={(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            size="sm"
            icon={wtOn ? "layers" : "branch"}
            tooltip={label}
            aria-label={label}
            className="min-w-0 shrink!"
            data-fit-btn=""
            disabled={busy}
          >
            <span className="fit-name font-mono text-[12px]" data-fit-hide={TOP_ROW.branchIcon}>
              {name}
            </span>
            {dirty > 0 && !wtOn && <span className="size-1.5 shrink-0 rounded-full bg-warning" aria-hidden />}
            <span className="inline-flex shrink-0" data-fit-hide={TOP_ROW.branchIcon}>
              <Icon name="chev-d" size={12} className="text-text-muted" />
            </span>
          </Button>
        )}
      >
        <div className="p-1">
          <input
            type="search"
            aria-label="Find a branch"
            placeholder="Find a branch"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className={inputClass({ size: "sm" })}
          />
        </div>
        {wtOn && <MenuNote>Start the worktree from</MenuNote>}
        {shown.length === 0 && <MenuNote>No branch matches “{query.trim()}”.</MenuNote>}
        {shown.map((b) => (
          <MenuItem
            key={b.name}
            checked={wtOn ? b.name === wtBase : b.current}
            disabled={(wtOn ? b.name.startsWith("hub/job-") : !!b.lockedBy) || busy}
            description={branchNote(b, list.base, wtOn ? 0 : dirty)}
            onSelect={() => pick(b)}
          >
            <span className="font-mono text-[12px]">{b.name}</span>
          </MenuItem>
        ))}
        <MenuSeparator />
        {!wtOn && (
          <MenuItem
            icon="plus"
            description={`From ${name}`}
            onSelect={() => {
              setNewName("");
              setCreateError(undefined);
              setCreating(true);
            }}
          >
            Create new branch…
          </MenuItem>
        )}
        {wtOn && (
          <MenuItem
            icon="settings"
            description="Setup command and files to copy"
            onSelect={() => {
              setSettings(null);
              setSettingsOpen(true);
              const asked = folder;
              api
                .chatWorktreeSettings(asked)
                .then((s) => {
                  if (folderRef.current !== asked) return;
                  setSettings(s);
                  setSetupCmd(s.setupCommand);
                })
                .catch((e) => toast.show({ tone: "danger", message: reason(e) }));
            }}
          >
            Worktree settings…
          </MenuItem>
        )}
        {worktree && (
          <MenuSwitch
            icon="layers"
            checked={wtOn}
            onChange={worktree.onToggle}
            description={
              wtOn ? `A separate copy on a new branch from ${wtBase}` : "Off: this chat works in the folder itself"
            }
          >
            Worktree
          </MenuSwitch>
        )}
      </Menu>

      <Dialog
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        closeDisabled={busy}
        title="Worktree settings"
        description="Saved for this repo. They apply to each new worktree made from it."
        onSubmit={() => {
          const asked = folder;
          setBusy(true);
          api
            .setChatWorktreeSetup(asked, setupCmd)
            .then(() => {
              setSettingsOpen(false);
              toast.show({
                tone: "success",
                message: setupCmd.trim() ? "Setup command saved" : "Setup command cleared",
              });
            })
            .catch((e) => toast.show({ tone: "danger", message: reason(e) }))
            .finally(() => setBusy(false));
        }}
        footer={
          <>
            <Button variant="ghost" onClick={() => setSettingsOpen(false)} disabled={busy}>
              Cancel
            </Button>
            <Button variant="primary" type="submit" busy={busy} disabled={!settings}>
              Save settings
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <FormField
            label="Setup command"
            hint="Runs inside each new worktree before the chat starts, so the agent can build and test. Files it makes should be ignored by git (.gitignore), or they count as uncommitted changes and block Remove. Leave it empty for none."
          >
            {(control) => (
              <input
                {...control}
                autoFocus
                value={setupCmd}
                onChange={(e) => setSetupCmd(e.target.value)}
                placeholder="npm install"
                className={inputClass({ mono: true })}
              />
            )}
          </FormField>
          <p className="text-[12px] text-text-secondary">
            Ignored files such as <span className="font-mono">.env</span> are copied when the repo's{" "}
            <span className="font-mono">.worktreeinclude</span> lists them (the same file Claude Code uses).{" "}
            {settings &&
              (settings.include?.length
                ? `This repo lists: ${settings.include.join(", ")}.`
                : "This repo has none, so nothing is copied.")}
          </p>
          {settings && (
            <p className="text-[12px] text-text-secondary">
              Worktrees are kept in <span className="font-mono break-all">{settings.location}</span>
            </p>
          )}
        </div>
      </Dialog>

      <Dialog
        open={confirmTo !== null}
        onClose={() => setConfirmTo(null)}
        closeDisabled={busy}
        title={`Switch to ${confirmTo ?? ""}?`}
        description={`This folder has ${plural(dirty, "uncommitted change")}. Stashing keeps them safe in git stash and leaves the folder clean for ${confirmTo ?? "the branch"}.`}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirmTo(null)} disabled={busy}>
              Cancel
            </Button>
            <Button variant="primary" busy={busy} onClick={() => confirmTo && doSwitch(confirmTo, true)}>
              Stash and switch
            </Button>
          </>
        }
      >
        <ul className="rounded-md border border-line bg-surface-sunk px-2.5 py-2 font-mono text-[12px] text-text-secondary">
          {list.dirtyFiles.map((f) => (
            <li key={f} className="truncate">
              {f}
            </li>
          ))}
          {dirty > list.dirtyFiles.length && (
            <li className="text-text-muted">and {dirty - list.dirtyFiles.length} more</li>
          )}
        </ul>
      </Dialog>

      <Dialog
        open={creating}
        onClose={() => setCreating(false)}
        closeDisabled={busy}
        title="Create new branch"
        description={`Starts from ${name} and switches to it. Uncommitted changes come along.`}
        onSubmit={create}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreating(false)} disabled={busy}>
              Cancel
            </Button>
            <Button variant="primary" type="submit" busy={busy} disabled={!newName.trim()}>
              Create branch
            </Button>
          </>
        }
      >
        <FormField label="Branch name" error={createError}>
          {(control) => (
            <input
              {...control}
              autoFocus
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="feat/short-name"
              className={inputClass({ mono: true })}
            />
          )}
        </FormField>
      </Dialog>
    </>
  );
}
