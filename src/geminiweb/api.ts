// Contract with the Rust `gemini_web` module (T-210): Google's gemini.google.com in one
// isolated native WebView2 child webview. Mirrors src-tauri/src/gemini_web/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Where the page's body sits, in CSS pixels from the window's top left. */
export interface WebRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Toolbar state emitted by `gemini-web://state`. */
export interface GeminiWebState {
  url: string;
  loading: boolean;
}

export type GeminiWebAction = "back" | "forward" | "reload" | "new_chat";

export const geminiWebApi = {
  open: (r: WebRect, visible: boolean) => invoke<void>("gemini_web_open", { x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  bounds: (r: WebRect, visible: boolean) =>
    invoke<void>("gemini_web_bounds", { x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  go: (action: GeminiWebAction) => invoke<void>("gemini_web_go", { action }),
  openExternal: () => invoke<void>("gemini_web_open_external"),
  close: () => invoke<void>("gemini_web_close"),
  onState: (cb: (s: GeminiWebState) => void): Promise<UnlistenFn> =>
    listen<GeminiWebState>("gemini-web://state", (e) => cb(e.payload)),
};
