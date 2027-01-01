// Contract between the approval UI and the Rust approval broker (src-tauri/src/approvals, T-065).
// A Claude Code chat or build-job worker in "Ask every time" (or a plan in Plan only) sends
// each permission request here; the owner's answer goes back to the CLI.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Who is asking. Mirrors `ApprovalSource` in approvals/mod.rs. */
export type ApprovalSource =
  | { kind: "chat"; chatId: string | null; model: string | null }
  | { kind: "job"; jobId: string; taskId: string; agentId: string; role: string; provider: string; model: string };

export type RequestKind = "command" | "file" | "plan" | "question" | "other";

/** One permission request waiting for the owner. Mirrors `ApprovalRequest` in approvals/mod.rs. */
export interface ApprovalRequest {
  id: string;
  source: ApprovalSource;
  /** The tool that asks: "Claude Code", "Antigravity" (T-140) or "Grok" (T-230). */
  agent: string;
  /** Who asks when it isn't the chat's own agent: "Subagent · Gemini Neon". */
  asker: string | null;
  /** The run's work folder (chat folder or worker worktree). */
  cwd: string;
  /** The agent's tool name: Bash, Edit, Write, ExitPlanMode, or Antigravity's run_command, ... */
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
  /** The card offers "Allow and switch to Auto" (T-209). */
  canSwitchAuto: boolean;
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
  /** Allow, and answer the rest of this reply from Central's safe list; the next message runs on Auto. */
  | { kind: "allowSwitchAuto" }
  | { kind: "approvePlanAcceptEdits" }
  /** The choices for an AskUserQuestion (T-089): each question's text to the chosen label(s) or own words. */
  | { kind: "question"; answers: Record<string, string> }
  | { kind: "deny"; reason?: string | null };

export const listApprovals = () => invoke<ApprovalRequest[]>("list_approvals");

export const answerApproval = (id: string, answer: ApprovalAnswer) => invoke<void>("answer_approval", { id, answer });

export const onApprovalRequested = (handler: (r: ApprovalRequest) => void): Promise<UnlistenFn> =>
  listen<ApprovalRequest>("approval-requested", (e) => handler(e.payload));

export const onApprovalResolved = (handler: (r: ApprovalResolved) => void): Promise<UnlistenFn> =>
  listen<ApprovalResolved>("approval-resolved", (e) => handler(e.payload));

/** One question of an `AskUserQuestion` request, as Claude Code sends it in the tool input. */
export interface AskedQuestion {
  question: string;
  header: string;
  multiSelect: boolean;
  options: { label: string; description: string }[];
}

/** The questions in a question request's input; anything malformed is left out. */
export function askedQuestions(input: Record<string, unknown>): AskedQuestion[] {
  const list = Array.isArray(input.questions) ? input.questions : [];
  return list.flatMap((q): AskedQuestion[] => {
    if (!q || typeof q !== "object" || typeof (q as { question?: unknown }).question !== "string") return [];
    const o = q as { question: string; header?: unknown; multiSelect?: unknown; options?: unknown };
    const options = (Array.isArray(o.options) ? o.options : []).flatMap((x) =>
      x && typeof x === "object" && typeof (x as { label?: unknown }).label === "string"
        ? [
            {
              label: (x as { label: string }).label,
              description:
                typeof (x as { description?: unknown }).description === "string"
                  ? (x as { description: string }).description
                  : "",
            },
          ]
        : [],
    );
    return [
      {
        question: o.question,
        header: typeof o.header === "string" ? o.header : "",
        multiSelect: o.multiSelect === true,
        options,
      },
    ];
  });
}
