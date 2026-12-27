// Entry point for the Review tab: the real Tauri commands, or the in-memory dev mock when the
// page runs in a plain browser (npm run dev).
import * as real from "./api";
import * as mock from "./devMock";

export const reviewApi: typeof real =
  !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
