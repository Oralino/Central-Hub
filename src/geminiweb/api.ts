// Contract with the Rust `gemini_web` module (T-210): Google's gemini.google.com in one
// isolated native WebView2 child webview. Mirrors src-tauri/src/gemini_web/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { GeminiFailure, GeminiMode, GeminiPage } from "./chat";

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

export type GeminiWebAction = "back" | "forward" | "reload" | "new_chat" | "sign_in";

export type GeminiAct =
  "send" | "stop" | "retry" | "older" | "modes" | "set_mode" | "show_chats" | "new_chat" | "open_chat" | "open_section";

export interface GeminiActResult {
  ok: boolean;
  reason?: GeminiFailure;
  /** Only for "modes". */
  modes?: GeminiMode[];
}

export const geminiWebApi = {
  /** `chat` is the chat a page that isn't open yet starts in. */
  open: (r: WebRect, visible: boolean, chat: string | null, visit: number) =>
    invoke<void>("gemini_web_open", { x: r.x, y: r.y, w: r.w, h: r.h, visible, chat, visit }),
  bounds: (r: WebRect, visible: boolean) =>
    invoke<void>("gemini_web_bounds", { x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  go: (action: GeminiWebAction) => invoke<void>("gemini_web_go", { action }),
  read: () => invoke<GeminiPage>("gemini_web_read"),
  /** `chat` is the chat a message is for; null for a new one. */
  act: (action: GeminiAct, value?: string, chat?: string | null) =>
    invoke<GeminiActResult>("gemini_web_act", { action, value, chat }),
  openExternal: () => invoke<void>("gemini_web_open_external"),
  /** Ignored when the owner has started a later visit meanwhile. */
  close: (visit: number) => invoke<void>("gemini_web_close", { visit }),
  onState: (cb: (s: GeminiWebState) => void): Promise<UnlistenFn> =>
    listen<GeminiWebState>("gemini-web://state", (e) => cb(e.payload)),
};
