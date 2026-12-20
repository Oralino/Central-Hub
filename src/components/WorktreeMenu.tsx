import { TOP_ROW } from "./composer/fitRow";
// The branch button of a chat that runs in its own worktree (T-101, mockup approved 2026-12-14):
// shows the worktree's branch and offers Create PR, Merge to…, Open folder and Remove worktree.
// Every action that changes a repository asks first in a Dialog and is never forced
// (src-tauri/src/chats/worktrees.rs). Disabled while a reply runs.
import { useCallback, useEffect, useRef, useState } from "react";
import { api as artifactApi } from "../artifacts/client";
import { api } from "../chats/client";
import type { BranchFate, ChatWorktree, MergeTarget, WorktreeStatus } from "../chats/api";
import { refreshWorktrees } from "../chats/worktrees";
import { Button, Dialog, FormField, Icon, Tooltip, inputClass, useToast } from "../ui";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "../ui/Menu";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const reason = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.");

type Open = null | "pr" | "merge" | "remove";

export function WorktreeMenu({
  worktree,
  disabled = false,
  refreshKey = 0,
}: {
  worktree: ChatWorktree;
  /** True while a reply is running in this chat. */
  disabled?: boolean;
  /** Changes when a reply finished: reads the status again. */
  refreshKey?: number;
}) {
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
  const path = worktree.path;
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
  useEffect(() => {
    if (!worktree.removed) void load(false);
  }, [load, refreshKey, worktree.removed]);

  const removed = worktree.removed;
  const name = removed ? "worktree removed" : worktree.branch;
  const unsent = status ? status.unpushed : 0;
  const dirty = status?.dirtyCount ?? 0;
  const label = removed
    ? `Worktree removed. ${worktree.note ?? ""}`.trim()
    : `Worktree on ${worktree.branch}, from ${worktree.base}` +
      (dirty ? `, ${plural(dirty, "uncommitted change")}` : "") +
      (unsent ? `, ${plural(unsent, "commit")} not on GitHub` : "");

  const button = (props: Record<string, unknown>) => (
    <Button
      {...props}
      variant="ghost"
      size="sm"
      icon="layers"
      aria-label={label}
      className="min-w-0 shrink!"
      data-fit-btn=""
    >
      <span className="fit-name font-mono text-[12px]" data-fit-hide={TOP_ROW.branchIcon}>
        {name}
      </span>
      {!removed && (dirty > 0 || unsent > 0) && (
        <span className="size-1.5 shrink-0 rounded-full bg-warning" aria-hidden />
      )}
      <span className="inline-flex shrink-0" data-fit-hide={TOP_ROW.branchIcon}>
        <Icon name="chev-d" size={12} className="text-text-muted" />
      </span>
    </Button>
  );

  if (disabled) {
    return (
      <Tooltip content={`${label}. Wait for the reply to finish.`}>
        <span className="inline-flex">{button({ disabled: true })}</span>
      </Tooltip>
    );
  }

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
        const start = t.find((x) => x.branch === worktree.base && !x.blocked);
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
  const unavailable = !removed && status !== null && !status.exists;
  const pr = status?.worktree.pr ?? worktree.pr;

  return (
    <>
      <Menu
        label="Worktree"
        placement="top-start"
        width={340}
        onOpen={() => void load(true)}
        trigger={(trigger) => button({ ...trigger, tooltip: label })}
      >
        {removed ? (
          <MenuNote>{worktree.note ?? "This chat's worktree was removed."}</MenuNote>
        ) : (
          <>
            <MenuNote>
              <span className="font-mono">{worktree.branch}</span> from{" "}
              <span className="font-mono">{worktree.base}</span>
              {pr ? ` · PR #${pr}` : ""}
              {status &&
                !unavailable &&
                ` · ${baseGone ? `${worktree.base} no longer exists · ` : ""}${ahead ? plural(ahead, "commit") + " ahead" : "no commits yet"}${dirty ? ` · ${plural(dirty, "uncommitted change")}` : ""}${status.sizeMb !== null ? ` · ${status.sizePartial ? "over " : ""}${status.sizeMb} MB` : ""}`}
            </MenuNote>
            {unavailable && (
              <MenuNote>This worktree's folder isn't available right now (the drive may be unplugged).</MenuNote>
            )}
            <MenuNote>
              <span className="font-mono break-all">{path}</span>
            </MenuNote>
            <MenuSeparator />
            <MenuItem
              icon="send"
              disabled={!status || unavailable || baseGone || (pr ? unsent === 0 : ahead === 0)}
              description={baseGone ? `${worktree.base} no longer exists` : `Into ${worktree.base}`}
              onSelect={() => {
                dialogSeqRef.current += 1;
                setOpen("pr");
              }}
            >
              {pr ? `Push to PR #${pr}…` : "Create PR…"}
            </MenuItem>
            <MenuItem
              icon="merge"
              disabled={!status || unavailable}
              description="Into a local branch"
              onSelect={openMerge}
            >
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
              Remove worktree…
            </MenuItem>
          </>
        )}
      </Menu>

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
        title="Remove this worktree?"
        description={`Deletes the folder${status?.sizeMb != null ? ` and frees ${status.sizePartial ? "over " : ""}${status.sizeMb} MB` : ""}, including git-ignored files such as node_modules and .env files (even if edited here). Refused if it has uncommitted tracked or untracked changes; the hub never forces it. Close programs using the folder first. This chat becomes read-only.`}
        footer={
          <>
            <Button variant="ghost" onClick={closeDialog} disabled={busy}>
              Cancel
            </Button>
            <Button
              variant="danger"
              busy={busy}
              disabled={!status || !status.exists || !fate || !!fateError || dirty > 0}
              onClick={() => run(api.removeChatWorktree(path).then((f) => `Worktree removed. ${f.reason}`))}
            >
              Remove worktree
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
}
