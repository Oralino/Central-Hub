// Entry point for the approval UI: the real Tauri commands, or the dev mock when the page runs
// in a plain browser (npm run dev).
import * as real from "./api";
import * as mock from "./devMock";

export const api: Pick<typeof real, "listApprovals" | "answerApproval" | "onApprovalRequested" | "onApprovalResolved"> =
  !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : mock;
