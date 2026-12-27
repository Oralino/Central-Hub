// Entry point for Roster components: real Tauri commands, or the in-memory dev mock
// when running in a plain browser (`npm run dev`).
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
