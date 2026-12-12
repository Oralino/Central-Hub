// Entry point for updater UI components: real Tauri commands or the browser dev mock.
import * as real from "./api";
import * as mock from "./devMock";

export const api: typeof real = "__TAURI_INTERNALS__" in window ? real : { ...real, ...mock };
