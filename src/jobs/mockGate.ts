// Dev-mock switch for the "Waiting for you" states (npm run dev in a plain browser only). Open the page
// with `?mock=<state>` to land on the screen of that state; `?mock=all` adds the same jobs without
// choosing one. Without the parameter nothing here is added and the mock jobs stay as they were.
//
//   review-pending  the review prompt (Run review, Skip review)
//   qa-pending      "Review approved, ready for QA" (Run QA, Skip QA)
//   qa-failed       QA failed with the failing check and Send back
//   review-changes  the reviewer asked for changes (Send back, Override)
//   review-cap      the round limit (Take over, Override)
//   review-skipped  after "Skip review": the neutral tag, the QA prompt
//   reviewing       a reviewer is running (blue)
//   qa-running      QA is running (blue)
//   restarted       a prompt after an app restart: no Run or Skip
//   needs-you       the "Needs you" inbox with the two prompt rows
//
// The OS toasts of the same states are the core's and are not drawn by the browser mock.

export const MOCK_GATE_STATES = [
  "review-pending",
  "qa-pending",
  "qa-failed",
  "review-changes",
  "review-cap",
  "review-skipped",
  "reviewing",
  "qa-running",
  "restarted",
  "needs-you",
] as const;
export type MockGateState = (typeof MOCK_GATE_STATES)[number];

/** The job each state opens on (the existing mock jobs for the round limit and the running reviewer). */
export const MOCK_GATE_JOB: Record<Exclude<MockGateState, "needs-you">, string> = {
  "review-pending": "job-050",
  "qa-pending": "job-051",
  "qa-failed": "job-052",
  "review-changes": "job-053",
  "review-cap": "job-045",
  "review-skipped": "job-054",
  reviewing: "job-047",
  "qa-running": "job-056",
  restarted: "job-055",
};

/** The `mock` value of the page address; null outside a plain browser or when it is not set. */
export function mockGateParam(): MockGateState | "all" | null {
  if (!import.meta.env.DEV || typeof window === "undefined" || "__TAURI_INTERNALS__" in window) return null;
  const value = new URLSearchParams(window.location.search).get("mock");
  if (value === "all") return "all";
  return (MOCK_GATE_STATES as readonly string[]).includes(value ?? "") ? (value as MockGateState) : null;
}

/** The job the Jobs screen opens on for the chosen state; null opens the list. */
export function mockInitialJob(): string | null {
  if (!import.meta.env.DEV) return null;
  const mock = mockGateParam();
  return mock && mock !== "all" && mock !== "needs-you" ? MOCK_GATE_JOB[mock] : null;
}

/** The screen the app opens on for the chosen state; null leaves the default. */
export function mockInitialView(): "jobs" | "needsyou" | null {
  const mock = mockGateParam();
  if (!mock) return null;
  return mock === "needs-you" ? "needsyou" : "jobs";
}
