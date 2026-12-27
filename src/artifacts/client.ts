// Entry point for the artifact bodies: the real Tauri commands, or the dev mock when the page
// runs in a plain browser (npm run dev).
import { artifactsApi } from "./api";
import * as mock from "./devMock";

export const api: typeof artifactsApi =
  !import.meta.env.DEV || "__TAURI_INTERNALS__" in window
    ? artifactsApi
    : ({ ...artifactsApi, ...mock } as typeof artifactsApi);
