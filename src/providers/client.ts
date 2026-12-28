// Entry point for the API providers UI: the real Tauri commands, or the in-memory dev mock when
// running in a plain browser (npm run dev). Mirrors src/extensions/client.ts.
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
