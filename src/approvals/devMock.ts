// Dev-only approval requests (T-065), so each dialog state can be shown without a real Claude
// Code run. In `npm run dev` (browser) the API below stands in for the Rust broker; in both the
// browser and `npm run tauri dev`, `store.ts` exposes `window.__hubApprovals.show("a")` and
// reads `?approvals=a,c` from the URL to inject these requests (ids start with "mock-" and are
// answered locally, never sent to the core).
import type { ApprovalAnswer, ApprovalRequest, ApprovalResolved } from "./api";

/** The mockup's states: a file edit, b command, c job worker with a queue, d plan, e timed out
 * (the chat can take a retry), e2 timed out with the retry unavailable, g another chat. */
export const MOCK_STATES = ["a", "b", "c", "d", "e", "e2", "g", "q"] as const;
export type MockState = (typeof MOCK_STATES)[number];

const CWD = "C:\\work\\acme-app";
let seq = 0;

function base(now: number, minutesLeft: number | null): Pick<ApprovalRequest, "id" | "createdAtMs" | "expiresAtMs"> {
  seq += 1;
  return {
    id: `mock-${seq}`,
    createdAtMs: now,
    expiresAtMs: minutesLeft === null ? null : now + minutesLeft * 60_000,
  };
}

function chatSource(chatId: string | null): ApprovalRequest["source"] {
  return { kind: "chat", chatId, model: "claude-sonnet-5-5" };
}

function jobSource(agentId: string, role: string, taskId: string): ApprovalRequest["source"] {
  return { kind: "job", jobId: "job-142", taskId, agentId, role, provider: "claudeCode", model: "sonnet" };
}

function fileEdit(now: number, chatId: string | null): ApprovalRequest {
  return {
    ...base(now, 9.7),
    source: chatSource(chatId),
    cwd: CWD,
    agent: "Claude Code",
    asker: null,
    toolName: "Edit",
    input: {
      file_path: `${CWD}\\src\\utils\\format.ts`,
      old_string:
        'export function formatDate(d: Date): string {\n  return d.toLocaleDateString("en-US");\n  // TODO: locale\n}',
      new_string:
        'export function formatDate(d: Date): string {\n  const locale = getUserLocale();\n  return new Intl.DateTimeFormat(locale, {\n    dateStyle: "medium",\n  }).format(d);\n}',
    },
    kind: "file",
    target: `${CWD}\\src\\utils\\format.ts`,
    rule: `Edit(${CWD}\\src\\utils\\format.ts)`,
    ruleBlocked: null,
    canSwitchAuto: true,
  };
}

function command(now: number, chatId: string | null): ApprovalRequest {
  const cmd = "New-Item -ItemType Directory -Path .\\exports -Force";
  return {
    ...base(now, 9.97),
    source: chatSource(chatId),
    cwd: CWD,
    agent: "Claude Code",
    asker: null,
    toolName: "PowerShell",
    input: { command: cmd, description: "Create the exports folder in the project root." },
    kind: "command",
    target: cmd,
    rule: `PowerShell(${cmd})`,
    ruleBlocked: null,
    canSwitchAuto: true,
  };
}

function plan(now: number, chatId: string | null): ApprovalRequest {
  return {
    ...base(now, 29.7),
    source: chatSource(chatId),
    cwd: CWD,
    agent: "Claude Code",
    asker: null,
    toolName: "ExitPlanMode",
    input: {
      plan: [
        "# Plan: add CSV export to the invoice list",
        "",
        "1. Add `exportInvoicesCsv()` in `src/invoices/export.ts`, streaming rows so large lists do not load into memory.",
        "2. Add an Export button to `InvoiceListToolbar.tsx` that calls it and saves through the existing file dialog.",
        "3. Write tests in `tests/csv.test.ts` for quoting, commas and empty lists.",
        "4. Document the format in `docs/export.md`.",
        "",
        "## Risks",
        "",
        "The toolbar component is also used by the receipts page, so the button must be hidden there.",
      ].join("\n"),
    },
    kind: "plan",
    target: "",
    rule: null,
    ruleBlocked: "A plan is approved one at a time.",
    canSwitchAuto: false,
  };
}

function question(now: number, chatId: string | null): ApprovalRequest {
  return {
    ...base(now, 29.7),
    source: chatSource(chatId),
    cwd: CWD,
    agent: "Claude Code",
    asker: null,
    toolName: "AskUserQuestion",
    input: {
      questions: [
        {
          question: "How should failed deliveries be retried?",
          header: "Retries",
          multiSelect: false,
          options: [
            { label: "Exponential backoff", description: "5 tries over about 1 hour. Recommended." },
            { label: "Fixed interval", description: "Every 5 minutes until it works." },
          ],
        },
      ],
    },
    kind: "question",
    target: "",
    rule: null,
    ruleBlocked: "A question is answered once.",
    canSwitchAuto: false,
  };
}

function jobQueue(now: number): ApprovalRequest[] {
  const cmd = "npm test -- --run csv";
  const wt = "C:\\hub\\worktrees\\job-142\\T3";
  return [
    {
      ...base(now, 8.25),
      source: jobSource("backend-dev", "Backend dev", "T3"),
      cwd: wt,
      agent: "Claude Code",
      asker: null,
      toolName: "Bash",
      input: { command: cmd, description: "Run the CSV tests to check the new endpoint." },
      kind: "command",
      target: cmd,
      rule: `Bash(${cmd})`,
      ruleBlocked: null,
      canSwitchAuto: false,
    },
    {
      ...base(now + 1, 9),
      source: jobSource("tester", "Tester", "T4"),
      cwd: wt,
      agent: "Claude Code",
      asker: null,
      toolName: "Edit",
      input: { file_path: "tests/csv.test.ts", old_string: "it.todo('csv')", new_string: "it('csv', () => {})" },
      kind: "file",
      target: "tests/csv.test.ts",
      rule: "Edit(tests/csv.test.ts)",
      ruleBlocked: null,
      canSwitchAuto: false,
    },
    {
      ...base(now + 2, 9.5),
      source: jobSource("docs", "Docs writer", "T5"),
      cwd: wt,
      agent: "Claude Code",
      asker: null,
      toolName: "Write",
      input: { file_path: "docs/export.md", content: "# CSV export\n\nColumns: number, date, total.\n" },
      kind: "file",
      target: "docs/export.md",
      rule: "Write(docs/export.md)",
      ruleBlocked: null,
      canSwitchAuto: false,
    },
  ];
}

/** The requests (and, for e, the timed-out resolution) one mockup state shows. `chatId` is the
 * chat in view, so a, b and d open as the modal; g uses another chat so it docks. */
export function mockState(
  state: MockState,
  chatId: string | null,
): { requests: ApprovalRequest[]; resolved?: ApprovalResolved & { devRetryBlocked?: string } } {
  const now = Date.now();
  switch (state) {
    case "a":
      return { requests: [fileEdit(now, chatId)] };
    case "b":
      return { requests: [command(now, chatId)] };
    case "c":
      return { requests: jobQueue(now) };
    case "d":
      return { requests: [plan(now, chatId)] };
    case "e": {
      const r = fileEdit(now - 600_000, chatId);
      return { requests: [], resolved: { request: { ...r, expiresAtMs: now }, outcome: "timedOut" } };
    }
    case "e2": {
      const r = fileEdit(now - 600_000, chatId);
      return {
        requests: [],
        resolved: {
          request: { ...r, expiresAtMs: now },
          outcome: "timedOut",
          devRetryBlocked: "The agent is still replying. Retry once it has finished.",
        },
      };
    }
    case "q":
      return { requests: [question(now, chatId)] };
    case "g":
      return { requests: [fileEdit(now, "mock-other-chat")] };
  }
}

// Browser preview stand-ins for the Rust commands: nothing pending, answers go nowhere.
export async function listApprovals(): Promise<ApprovalRequest[]> {
  return [];
}

export async function answerApproval(_id: string, _answer: ApprovalAnswer): Promise<void> {}

export async function onApprovalRequested(_handler: (r: ApprovalRequest) => void): Promise<() => void> {
  return () => {};
}

export async function onApprovalResolved(_handler: (r: ApprovalResolved) => void): Promise<() => void> {
  return () => {};
}
