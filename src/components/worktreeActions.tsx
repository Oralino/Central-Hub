// What a chat can do with the branch it works on in its own worktree (T-101): Create PR, Merge to…,
// Open folder and Remove. Since T-228 these sit in the branch menu (BranchPicker.tsx) under "This
// branch", so this hook returns the rows for the menu and the dialogs, which have to outlive it.
// Every action that changes a repository asks first in a Dialog and is never forced
// (src-tauri/src/chats/worktrees.rs).
import { useCallback, useEffect, useRef, useState } from "react";
import { api as artifactApi } from "../artifacts/client";
import { api } from "../chats/client";
import type { BranchFate, ChatWorktree, MergeTarget, WorktreeStatus } from "../chats/api";
import { refreshWorktrees } from "../chats/worktrees";
import { Button, Dialog, FormField, inputClass, useToast } from "../ui";
import { MenuItem, MenuNote } from "../ui/Menu";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const reason = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.");

type Open = null | "pr" | "merge" | "remove";

/** `worktree` is null for a chat in the project folder: there is nothing to do then. `refreshKey`
 * changes when a reply finished, which reads the status again. */
export function useWorktreeActions(worktree: ChatWorktree | null, refreshKey = 0) {
  const toast = useToast();
  const [status, setStatus] = useState<WorktreeStatus | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [busy, setBusy] = useState(false);
  const [targets, setTargets] = useState<MergeTarget[] | null>(null);
  const [target, setTarget] = useState("");
  const [fate, setFate] = useState<BranchFate | null>(null);
  const [fateError, setFateError] = useState<string | null>(null);
  // Error toasts stay until dismissed: once a retry works, close the errors it resolved.
  const errorIds = useRef<number[]>([]);
  const path = worktree?.path ?? "";
  const live = !!worktree && !worktree.removed;
  const pathRef = useRef(path);
  pathRef.current = path;
  // Sequence counters drop stale responses after switching chats or reopening a dialog.
  const statusSeqRef = useRef(0);
  const dialogSeqRef = useRef(0);

  const load = useCallback(
    (includeSize = false) => {
      const asked = path;
      const seq = ++statusSeqRef.current;
      return api
        .chatWorktreeStatus(asked, includeSize)
        .then((next) => {
          if (pathRef.current === asked && statusSeqRef.current === seq) setStatus(next);
        })
        .catch(() => undefined);
    },
    [path],
  );
  // Switching to another worktree resets all state so actions never read the previous chat's counts.
  useEffect(() => {
    statusSeqRef.current += 1;
    dialogSeqRef.current += 1;
    setStatus(null);
    setOpen(null);
    setBusy(false);
    setTargets(null);
    setTarget("");
    setFate(null);
    setFateError(null);
  }, [path]);
  // The branch too: an agent can switch or rename it in its own folder.
  const branch = worktree?.branch;
  useEffect(() => {
    if (live) void load(false);
  }, [load, refreshKey, live, branch]);

  const dirty = status?.dirtyCount ?? 0;
  const closeDialog = () => {
    dialogSeqRef.current += 1;
    setOpen(null);
  };
  const done = (asked: string, message: string) => {
    errorIds.current.forEach((id) => toast.dismiss(id));
    errorIds.current = [];
    toast.show({ tone: "success", message });
    if (pathRef.current === asked) {
      closeDialog();
      void load(false);
    }
    void refreshWorktrees();
  };
  const run = (p: Promise<string>) => {
    const asked = path;
    setBusy(true);
    p.then((message) => done(asked, message))
      .catch((e) => errorIds.current.push(toast.show({ tone: "danger", message: reason(e) })))
      .finally(() => {
        if (pathRef.current === asked) setBusy(false);
      });
  };

  const openMerge = () => {
    const asked = path;
    const seq = ++dialogSeqRef.current;
    setTargets(null);
    setOpen("merge");
    api
      .chatWorktreeMergeTargets(asked)
      .then((t) => {
        if (pathRef.current !== asked || dialogSeqRef.current !== seq) return;
        setTargets(t);
        // Only the start branch is picked for the owner; never another branch by surprise.
        const start = t.find((x) => x.branch === worktree?.base && !x.blocked);
        setTarget(start?.branch ?? "");
      })
      .catch((e) => {
        if (pathRef.current !== asked || dialogSeqRef.current !== seq) return;
        setOpen(null);
        toast.show({ tone: "danger", message: reason(e) });
      });
  };
  const openRemove = () => {
    const asked = path;
    const seq = ++dialogSeqRef.current;
    setFate(null);
    setFateError(null);
    setOpen("remove");
    api
      .chatWorktreeBranchFate(asked)
      .then((f) => {
        if (pathRef.current !== asked || dialogSeqRef.current !== seq) return;
        setFate(f);
      })
      .catch((e) => {
        if (pathRef.current !== asked || dialogSeqRef.current !== seq) return;
        setFateError(reason(e));
      });
  };
  const picked = targets?.find((t) => t.branch === target) ?? null;
  const ahead = status?.ahead ?? 0;
  const baseGone = status ? !status.baseExists : false;
  const unavailable = status !== null && !status.exists;
  const unsent = status?.unpushed ?? 0;
  if (!worktree || !live) return { rows: null, dialogs: null, load, unsent: 0 };
  const pr = worktree.pr;
  // Nothing to open a pull request from: the branch is the one it would go into.
  const isBase = worktree.branch === worktree.base;

  const rows = (
    <>
      <MenuNote>
        {isBase ? (
          "The default branch"
        ) : (
          <>
            From <span className="font-mono">{worktree.base}</span>
          </>
        )}
        {pr ? `, PR #${pr}` : ""}
        {status &&
          !unavailable &&
          `, ${baseGone ? `${worktree.base} no longer exists, ` : ""}${ahead ? plural(ahead, "commit") + " ahead" : "no commits yet"}${dirty ? `, ${plural(dirty, "uncommitted change")}` : ""}${status.sizeMb !== null ? `, ${status.sizePartial ? "over " : ""}${status.sizeMb} MB` : ""}`}
      </MenuNote>
      {unavailable && (
        <MenuNote>This worktree's folder isn't available right now (the drive may be unplugged).</MenuNote>
      )}
      <MenuNote>
        <span className="font-mono break-all">{path}</span>
      </MenuNote>
      <MenuItem
        icon="send"
        disabled={!status || unavailable || baseGone || isBase || (pr ? unsent === 0 : ahead === 0)}
        description={baseGone ? `${worktree.base} no longer exists` : `Into ${worktree.base}`}
        onSelect={() => {
          dialogSeqRef.current += 1;
          setOpen("pr");
        }}
      >
        {pr ? `Push to PR #${pr}…` : "Create PR…"}
      </MenuItem>
      <MenuItem icon="merge" disabled={!status || unavailable} description="Into a local branch" onSelect={openMerge}>
        Merge to…
      </MenuItem>
      <MenuItem
        icon="folder"
        disabled={unavailable}
        onSelect={() =>
          void artifactApi
            .openExternal(path, null)
            .catch((e) => toast.show({ tone: "danger", message: `Couldn't show the folder: ${reason(e)}` }))
        }
      >
        Open folder
      </MenuItem>
      <MenuItem icon="trash" disabled={unavailable} onSelect={openRemove}>
        Remove this folder…
      </MenuItem>
    </>
  );
  const dialogs = (
    <>
      <Dialog
        open={open === "pr"}
        onClose={closeDialog}
        closeDisabled={busy}
        title={pr ? `Push to PR #${pr}?` : `Create a PR from ${worktree.branch}?`}
        description={
          pr
            ? "Adds the new commits to the PR and runs its checks again. Never forced."
            : `Pushes ${worktree.branch} to GitHub and opens a pull request into ${worktree.base}, the branch it started from. Never forced.`
        }
        footer={
          <>
            <Button variant="ghost" onClick={closeDialog} disabled={busy}>
              Cancel
            </Button>
            <Button
              variant="primary"
              busy={busy}
              onClick={() =>
                run(
                  api
                    .chatWorktreeCreatePr(path)
                    .then((r) =>
                      pr
                        ? `Pushed to PR #${r.number}`
                        : r.created
                          ? `Opened PR #${r.number}`
                          : `Pushed, and linked PR #${r.number}, which was already open on GitHub`,
                    ),
                )
              }
            >
              {pr ? "Push to PR" : "Create PR"}
            </Button>
          </>
        }
      >
        <pre className="rounded-md border border-line bg-surface-sunk px-2.5 py-2 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {`git push -u origin ${worktree.branch}${pr ? "" : `\ngh pr create --base ${worktree.base} --head ${worktree.branch} --fill`}`}
        </pre>
      </Dialog>

      <Dialog
        open={open === "merge"}
        onClose={closeDialog}
        closeDisabled={busy}
        title={`Merge ${worktree.branch} into…`}
        description="For local work: the merge stays on this PC and nothing is pushed."
        footer={
          <>
            <Button variant="ghost" onClick={closeDialog} disabled={busy}>
              Cancel
            </Button>
            <Button
              variant="primary"
              busy={busy}
              disabled={!picked || !!picked.blocked}
              onClick={() => run(api.chatWorktreeMerge(path, target))}
            >
              Merge branch
            </Button>
          </>
        }
      >
        <FormField
          label="Into"
          hint={
            picked
              ? picked.blocked
                ? `Can't merge into ${picked.branch}: ${picked.blocked}.`
                : picked.folder
                  ? `Runs in ${picked.folder}, where ${picked.branch} is checked out. Refused if the merge would conflict.`
                  : `${picked.branch} isn't checked out anywhere, so the hub merges in a temporary worktree and removes it afterwards. Refused if the merge would conflict.`
              : targets
                ? "No branch to merge into."
                : "Reading branches…"
          }
        >
          {(control) => (
            <select
              {...control}
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              disabled={!targets}
              className={inputClass({ mono: true })}
            >
              <option value="" disabled>
                Pick a branch
              </option>
              {(targets ?? []).map((t) => (
                <option key={t.branch} value={t.branch} disabled={!!t.blocked}>
                  {t.branch}
                  {t.blocked ? ` (${t.blocked})` : ""}
                </option>
              ))}
            </select>
          )}
        </FormField>
      </Dialog>

      <Dialog
        open={open === "remove"}
        onClose={closeDialog}
        closeDisabled={busy}
        title={`Remove the folder of ${worktree.branch}?`}
        description={`Deletes the folder${status?.sizeMb != null ? ` and frees ${status.sizePartial ? "over " : ""}${status.sizeMb} MB` : ""}, including git-ignored files such as node_modules and .env files (even if edited here). Refused if it has uncommitted tracked or untracked changes; the hub never forces it. Close programs using the folder first. This chat, and any other on this branch, goes back to the project folder.`}
        footer={
          <>
            <Button variant="ghost" onClick={closeDialog} disabled={busy}>
              Cancel
            </Button>
            <Button
              variant="danger"
              busy={busy}
              disabled={!status || !status.exists || !fate || !!fateError || dirty > 0}
              onClick={() => run(api.removeChatWorktree(path).then((f) => `Folder removed. ${f.reason}`))}
            >
              Remove folder
            </Button>
          </>
        }
      >
        {dirty > 0 && (
          <p className="mb-2 text-[13px] text-danger">
            It has {plural(dirty, "uncommitted change")}, so it can't be removed yet. Ask the agent to commit them, or
            open the folder and deal with them.
          </p>
        )}
        {fateError ? (
          <p className="text-[13px] text-danger" role="alert">
            Couldn't check whether the branch is merged: {fateError} Close this dialog and try again.
          </p>
        ) : (
          <p className="text-[13px] text-text-secondary">
            {fate === null
              ? "Checking whether the branch is fully merged…"
              : fate.delete
                ? `The branch ${worktree.branch} will be deleted because ${fate.reason}.`
                : `The branch ${worktree.branch} will be kept because ${fate.reason}. Its commits stay safe on it.`}
          </p>
        )}
      </Dialog>
    </>
  );
  return { rows, dialogs, load, unsent };
}
