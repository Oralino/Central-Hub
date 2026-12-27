// Entry point for the chat components: the real Tauri commands, or the dev mock when the
// page runs in a plain browser (npm run dev).
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
