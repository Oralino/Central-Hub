import { TOP_ROW } from "./composer/fitRow";
// The branch button of the chat box (T-096), right of the folder button. Every chat has its own
// branch (T-228, mockup approved 2027-01-01): picking one moves only this chat to that branch's
// folder (src-tauri/src/chats/moves.rs). A new chat starts in the project folder, on its branch,
// unless the owner picks another or turns on "Own branch" for a new one. The project folder itself changes branch only through "Switch the project folder…".
// Hidden when the folder is not a git repository. Nothing is forced or discarded. Disabled while a
// reply runs, because the files under a running agent must not change.
import { useCallback, useEffect, useRef, useState } from "react";
import { branchNote, plural } from "../chats/branchNote";
import { api } from "../chats/client";
import { refreshWorktrees } from "../chats/worktrees";
import type {
  BranchFolder,
  BranchInfo,
  BranchList,
  ChatSummary,
  ChatWorktree,
  CreateWorktreeResult,
  WorktreeSettings,
} from "../chats/api";
import { Button, Checkbox, Dialog, FormField, Icon, Tooltip, inputClass, useToast } from "../ui";
import { Menu, MenuGroup, MenuItem, MenuNote, MenuSeparator, MenuSwitch } from "../ui/Menu";
import { useWorktreeActions } from "./worktreeActions";

/** What happened while a branch's folder was made, for a toast. */
export function folderNote(made: CreateWorktreeResult | null): { text: string; failed: boolean } {
  if (!made) return { text: "", failed: false };
  const copied = made.copied.length
    ? ` Copied ${made.copied.length === 1 ? made.copied[0] : `${made.copied.length} files`}.`
    : "";
  const skipped = made.skipped ? ` ${plural(made.skipped, "listed file")} skipped: over the copy limit.` : "";
  const warn = made.copyWarning ? ` Warning: ${made.copyWarning}.` : "";
  const s = made.setup;
  const setup = !s
    ? ""
    : s.ok
      ? ` Ran ${s.command} (${s.seconds} s).`
      : ` The setup command failed: ${s.tail.slice(-300)}`;
  return { text: `${copied}${skipped}${warn}${setup}`, failed: !!made.copyWarning || (!!s && !s.ok) };
}

const reason = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.");

/** What a new chat starts on, before its first message: owned by the chat view, which makes the
 * folder when the message is sent. With `own`, a new branch from `branch`; without, `branch`
 * itself. `branch` null means the one the project folder is on. */
export interface NewChatBranch {
  own: boolean;
  branch: string | null;
  onOwn: (own: boolean) => void;
  onBranch: (branch: string) => void;
}

export function BranchPicker({
  folder,
  chat,
  worktree = null,
  disabled = false,
  refreshKey = 0,
  onMoving,
  newChat,
}: {
  /** Where the chat works, or the project folder of a new chat. */
  folder: string;
  /** The open chat; none for a new one. */
  chat?: ChatSummary;
  /** The worktree `folder` is, when the chat works in one. */
  worktree?: ChatWorktree | null;
  /** True while a reply is running in this chat. */
  disabled?: boolean;
  /** Changes when something may have changed the repository (a reply finished): reads again. */
  refreshKey?: number;
  /** True while the chat is being moved: a message sent then would start in the old folder. */
  onMoving?: (moving: boolean) => void;
  newChat?: NewChatBranch;
}) {
  const toast = useToast();
  // A removed folder can't be read: the project's branches are what the chat can go on with.
  const gone = !!worktree?.removed;
  const readFrom = gone && worktree ? worktree.repo : folder;
  const [list, setList] = useState<BranchList | null>(null);
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [bring, setBring] = useState(false);
  const [createError, setCreateError] = useState<string | undefined>();
  const [projectOpen, setProjectOpen] = useState(false);
  const [projectTo, setProjectTo] = useState("");
  const [projectError, setProjectError] = useState<string | undefined>();
  const [moreOpen, setMoreOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [setupCmd, setSetupCmd] = useState("");
  const [settings, setSettings] = useState<WorktreeSettings | null>(null);
  const folderRef = useRef(readFrom);
  folderRef.current = readFrom;
  const actions = useWorktreeActions(worktree, refreshKey);

  const load = useCallback(() => {
    const asked = readFrom;
    return (
      api
        .listBranches(asked)
        .then((l) => {
          if (folderRef.current === asked) setList(l);
        })
        // A failed read keeps the last list: the button and any open dialog stay where they are.
        .catch(() => undefined)
    );
  }, [readFrom]);
  // Another folder: forget the old list. A refresh keeps it until the new one arrives.
  useEffect(() => setList(null), [readFrom]);
  useEffect(() => {
    void load();
  }, [load, refreshKey]);

  if (!list?.isRepo) return null;
  const own = !!newChat?.own && list.hasCommits;
  const here = list.current ?? "Detached HEAD";
  const start = newChat?.branch ?? list.current ?? list.base ?? "main";
  const name = gone ? "pick a branch" : own ? `new branch from ${start}` : newChat ? (newChat.branch ?? here) : here;
  const dirty = gone ? 0 : list.dirtyCount;
  const elsewhere = !!newChat && (own || name !== here);
  // What a chat on another branch won't see.
  const staying =
    elsewhere && dirty > 0
      ? `${plural(dirty, "uncommitted change")} ${dirty === 1 ? "stays" : "stay"} in the project folder`
      : "";
  const label = gone
    ? `This chat's folder was removed. ${worktree?.note ?? ""}`.trim()
    : own
      ? `A new branch from ${start}, only for this chat${staying ? `. ${staying}` : ""}`
      : `Branch: ${name}` +
        (staying ? `. ${staying}` : dirty ? `, ${plural(dirty, "uncommitted change")}` : "") +
        (actions.unsent ? `, ${plural(actions.unsent, "commit")} not on GitHub` : "");
  const dot = !elsewhere && (dirty > 0 || actions.unsent > 0);

  const button = (props: Record<string, unknown>) => (
    <Button {...props} variant="ghost" size="sm" icon="branch" className="min-w-0 shrink!" data-fit-btn="">
      <span className="fit-name font-mono text-[12px]" data-fit-hide={TOP_ROW.branchIcon}>
        {name}
      </span>
      {dot && <span className="size-1.5 shrink-0 rounded-full bg-warning" aria-hidden />}
      <span className="inline-flex shrink-0" data-fit-hide={TOP_ROW.branchIcon}>
        <Icon name="chev-d" size={12} className="text-text-muted" />
      </span>
    </Button>
  );

  if (disabled) {
    // A disabled button gets no pointer events, so the hint sits on a wrapper: the owner can still
    // read the branch and why it can't be changed, even when the name has collapsed to its icon.
    const why = `${label}. Wait for the reply to finish.`;
    return (
      <Tooltip content={why}>
        <span className="inline-flex min-w-0">{button({ disabled: true, "aria-label": why })}</span>
      </Tooltip>
    );
  }

  /** The chat works elsewhere now; `chat-moved` tells the rest of the app. */
  const moved = (to: BranchFolder) => {
    void refreshWorktrees();
    const note = folderNote(to.created);
    const brought = to.brought ? ` Brought ${plural(to.brought, "changed file")}.` : "";
    toast.show({
      tone: note.failed ? "danger" : "success",
      message: `This chat now works on ${to.branch}. Other chats stay on their branches.${brought}${note.text}`,
    });
  };
  const done = () => {
    setBusy(false);
    onMoving?.(false);
  };
  const pick = (b: BranchInfo) => {
    if (newChat) return newChat.onBranch(b.name);
    if (!chat || (b.current && !gone)) return;
    setBusy(true);
    onMoving?.(true);
    api
      .moveChatToBranch(chat.tool, chat.id, b.name)
      .then(moved)
      .catch((e) => {
        toast.show({ tone: "danger", message: reason(e) });
        void load();
      })
      .finally(done);
  };
  const create = () => {
    const n = newName.trim();
    if (!n || !chat) return;
    setBusy(true);
    onMoving?.(true);
    setCreateError(undefined);
    api
      .createChatBranch(chat.tool, chat.id, n, bring && dirty > 0)
      .then((to) => {
        setCreating(false);
        moved(to);
      })
      .catch((e) => setCreateError(reason(e)))
      .finally(done);
  };
  const switchProject = () => {
    const asked = readFrom;
    setBusy(true);
    setProjectError(undefined);
    api
      .switchBranch(asked, projectTo, dirty > 0)
      .then((r) => {
        // The owner may have opened another folder while git worked: don't show this one's list there.
        if (folderRef.current === asked) setList(r.list);
        setProjectOpen(false);
        toast.show({
          tone: "success",
          message: `The project folder is on ${projectTo} now.${r.stashed ? " Its changes are in git stash." : ""}`,
        });
      })
      .catch((e) => setProjectError(reason(e)))
      .finally(() => setBusy(false));
  };
  const openSettings = () => {
    const asked = readFrom;
    setSettings(null);
    setSettingsOpen(true);
    api
      .chatWorktreeSettings(asked)
      .then((s) => {
        if (folderRef.current !== asked) return;
        setSettings(s);
        setSetupCmd(s.setupCommand);
      })
      .catch((e) => toast.show({ tone: "danger", message: reason(e) }));
  };

  const stay = dirty === 1 ? "it stays" : "they stay";
  const q = query.trim().toLowerCase();
  // The one in use first, then the default, then the newest work.
  const rank = (b: BranchInfo) => (b.current && !gone ? 0 : b.name === list.base ? 1 : 2);
  const shown = list.branches.filter((b) => b.name.toLowerCase().includes(q)).sort((a, b) => rank(a) - rank(b));
  const jobs = (b: BranchInfo) => b.name.startsWith("hub/job-");
  return (
    <>
      <Menu
        label="Branch"
        placement="top-start"
        width={340}
        trapTab
        onOpen={() => {
          setQuery("");
          setMoreOpen(false);
          void load();
          if (worktree && !gone) void actions.load(true);
        }}
        trigger={(trigger) => button({ ...trigger, tooltip: label, "aria-label": label, disabled: busy, busy })}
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
        {gone && <MenuNote>{worktree?.note ?? "This chat's folder was removed."} Pick a branch to go on.</MenuNote>}
        {own && <MenuNote>Start the new branch from</MenuNote>}
        {shown.length === 0 && <MenuNote>No branch matches “{query.trim()}”.</MenuNote>}
        {/* Only the list scrolls, so what is under it stays in view in a repo with many branches. */}
        <div className={`overflow-y-auto ${moreOpen ? "max-h-36" : "max-h-72"}`}>
          {shown.map((b) => (
            <MenuItem
              key={b.name}
              checked={newChat ? b.name === (own ? start : name) : b.current && !gone}
              disabled={(own ? jobs(b) : !!b.lockedBy || jobs(b)) || busy}
              description={branchNote(
                own ? { ...b, lockedBy: null, usedBy: [], inProject: false } : b,
                list.base,
                elsewhere ? 0 : dirty,
              )}
              onSelect={() => pick(b)}
            >
              <span className="font-mono text-[12px]">{b.name}</span>
            </MenuItem>
          ))}
        </div>
        {staying && (
          <MenuNote>
            {staying}. This chat won't see {dirty === 1 ? "it" : "them"}.
          </MenuNote>
        )}
        {!gone && <MenuSeparator />}
        {chat && !gone && (
          <MenuItem
            icon="plus"
            disabled={!list.hasCommits}
            description={`For this chat only, from ${here}`}
            onSelect={() => {
              setNewName("");
              setBring(true);
              setCreateError(undefined);
              setCreating(true);
            }}
          >
            Create new branch…
          </MenuItem>
        )}
        {actions.rows && (
          <MenuGroup
            label="This branch"
            collapsed={!moreOpen}
            onToggle={() => setMoreOpen((o) => !o)}
            icon="branch"
            description="Create PR, merge, open folder, remove"
          >
            {actions.rows}
          </MenuGroup>
        )}
        {chat && !worktree && (
          <MenuItem
            icon="folder"
            description="Changes the branch for every chat in it"
            onSelect={() => {
              setProjectTo("");
              setProjectError(undefined);
              setProjectOpen(true);
            }}
          >
            Switch the project folder…
          </MenuItem>
        )}
        {own && (
          <MenuItem icon="settings" description="Setup command and files to copy" onSelect={openSettings}>
            New branch settings…
          </MenuItem>
        )}
        {newChat && (
          <MenuSwitch
            icon="branch"
            checked={own}
            disabled={!list.hasCommits}
            onChange={newChat.onOwn}
            description={
              !list.hasCommits
                ? "Needs a first commit in this project"
                : own
                  ? "This chat gets its own folder, apart from the others"
                  : `Off: this chat stays on ${name} until you or the model makes a new branch`
            }
          >
            Own branch
          </MenuSwitch>
        )}
      </Menu>
      {actions.dialogs}

      <Dialog
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        closeDisabled={busy}
        title="New branch settings"
        description="Saved for this repo. They apply each time a branch gets its own folder."
        onSubmit={() => {
          const asked = readFrom;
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
            hint="Runs inside each new folder before the chat starts, so the agent can build and test. Files it makes should be ignored by git (.gitignore), or they count as uncommitted changes and block Remove. Leave it empty for none."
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
              The folders are kept in <span className="font-mono break-all">{settings.location}</span>
            </p>
          )}
        </div>
      </Dialog>

      <Dialog
        open={projectOpen}
        onClose={() => setProjectOpen(false)}
        closeDisabled={busy}
        title="Switch the project folder"
        description={`It is on ${here} now. Every chat that works in this folder follows, so use this only when you need the folder itself on another branch.`}
        onSubmit={switchProject}
        footer={
          <>
            <Button variant="ghost" onClick={() => setProjectOpen(false)} disabled={busy}>
              Cancel
            </Button>
            <Button variant="primary" type="submit" busy={busy} disabled={!projectTo}>
              {dirty > 0 ? "Stash and switch" : "Switch folder"}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <FormField
            label="Branch"
            error={projectError}
            hint="A branch a chat works on in its own folder can't be picked: git allows it in one folder only."
          >
            {(control) => (
              <select
                {...control}
                value={projectTo}
                onChange={(e) => setProjectTo(e.target.value)}
                className={inputClass({ mono: true })}
              >
                <option value="" disabled>
                  Pick a branch
                </option>
                {list.branches
                  .filter((b) => !b.current)
                  .map((b) => {
                    const taken = b.lockedBy
                      ? `checked out in ${b.lockedBy}`
                      : b.inWorktree
                        ? "in use by a chat"
                        : null;
                    return (
                      <option key={b.name} value={b.name} disabled={!!taken}>
                        {b.name}
                        {taken ? ` (${taken})` : ""}
                      </option>
                    );
                  })}
              </select>
            )}
          </FormField>
          {dirty > 0 && (
            <div className="flex flex-col gap-1.5">
              <p className="text-[12px] text-text-secondary">
                The folder has {plural(dirty, "uncommitted change")}. Stashing keeps {dirty === 1 ? "it" : "them"} safe
                in git stash.
              </p>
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
            </div>
          )}
        </div>
      </Dialog>

      <Dialog
        open={creating}
        onClose={() => setCreating(false)}
        closeDisabled={busy}
        title="Create new branch"
        description={`Starts from ${here}. Only this chat moves to it.`}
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
        <div className="flex flex-col gap-3">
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
          {dirty > 0 && (
            <div>
              <Checkbox
                checked={bring}
                onChange={setBring}
                label={dirty === 1 ? "Bring the uncommitted change" : `Bring the ${dirty} uncommitted changes`}
              />
              <p className="pl-6 text-[12px] text-text-muted">
                {worktree
                  ? `Off: ${stay} on this chat's old branch.`
                  : `Off: ${stay} in the project folder. Another chat may have made ${dirty === 1 ? "it" : "them"}.`}
              </p>
            </div>
          )}
        </div>
      </Dialog>
    </>
  );
}
