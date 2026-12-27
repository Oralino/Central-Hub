// Entry point for Settings > Phones: real Tauri commands, or the dev mock in a plain browser.
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
