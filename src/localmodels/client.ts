// The real Tauri commands for local model status (T-232), or the dev mock when the page runs in
// a plain browser (npm run dev). Used by store.ts and ModelsButton.tsx.
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
