// Contract between the approval UI and the Rust approval broker (src-tauri/src/approvals, T-065).
// A Claude Code chat or build-job worker in "Ask every time" (or a plan in Plan only) sends
// each permission request here; the owner's answer goes back to the CLI.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Who is asking. Mirrors `ApprovalSource` in approvals/mod.rs. */
export type ApprovalSource =
  | { kind: "chat"; chatId: string | null; model: string | null }
  | { kind: "job"; jobId: string; taskId: string; agentId: string; role: string; provider: string; model: string };

export type RequestKind = "command" | "file" | "plan" | "other";

/** One permission request waiting for the owner. Mirrors `ApprovalRequest` in approvals/mod.rs. */
export interface ApprovalRequest {
  id: string;
  source: ApprovalSource;
  /** The run's work folder (chat folder or worker worktree). */
  cwd: string;
  /** Claude Code's tool name: Bash, PowerShell, Edit, Write, ExitPlanMode, ... */
  toolName: string;
  /** The tool input exactly as the agent sent it. */
  input: Record<string, unknown>;
  kind: RequestKind;
  /** The command or path the request is about. */
  target: string;
  /** The exact rule "Allow for this chat/job" saves; null when it can only be allowed once. */
  rule: string | null;
  /** Why it can only be allowed once. */
  ruleBlocked: string | null;
  createdAtMs: number;
  /** When it is denied unanswered; null when the owner chose never. */
  expiresAtMs: number | null;
}

export type ApprovalOutcome = "allowed" | "denied" | "timedOut" | "cancelled";

export interface ApprovalResolved {
  request: ApprovalRequest;
  outcome: ApprovalOutcome;
}

/** The owner's answer. Mirrors `Answer` in approvals/mod.rs. */
export type ApprovalAnswer =
  | { kind: "allowOnce" }
  | { kind: "allowAlways" }
  | { kind: "approvePlanAcceptEdits" }
  | { kind: "deny"; reason?: string | null };

export const listApprovals = () => invoke<ApprovalRequest[]>("list_approvals");

export const answerApproval = (id: string, answer: ApprovalAnswer) => invoke<void>("answer_approval", { id, answer });

export const onApprovalRequested = (handler: (r: ApprovalRequest) => void): Promise<UnlistenFn> =>
  listen<ApprovalRequest>("approval-requested", (e) => handler(e.payload));

export const onApprovalResolved = (handler: (r: ApprovalResolved) => void): Promise<UnlistenFn> =>
  listen<ApprovalResolved>("approval-resolved", (e) => handler(e.payload));
