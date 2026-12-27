// The real file commands, or the dev mock when the page runs in a plain browser (npm run dev).
import { filesApi } from "./api";
import * as mock from "./devMock";

export const files: typeof filesApi =
  !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? filesApi : ({ ...filesApi, ...mock } as typeof filesApi);
