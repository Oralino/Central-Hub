// A prepared first message for the new-chat screen (T-088): Explore and Claude artifacts hand one
// to App, which opens a new chat with the text in the composer and the permission mode set.
// The owner picks the model and folder there with the usual controls and can edit the text.
// Jobs has no chat on screen, so it asks through an event (T-161): `openChatWith`.
import type { PermissionMode } from "../chats/api";

export interface ChatSeed {
  text: string;
  /** Null leaves the new-chat screen's own default. */
  mode: PermissionMode | null;
  /** The folder the chat starts in; without it the new-chat screen keeps its own. */
  folder?: string;
  /** Changes on every hand-off, so the same text can be sent twice. */
  n: number;
}

export const START_CHAT_EVENT = "hub:start-chat";
export interface StartChatRequest {
  text: string;
  /** The folder the new chat starts in. */
  folder: string;
}

/** Opens a new chat in `folder` with `text` in its message box; nothing is sent. App listens. */
export const openChatWith = (request: StartChatRequest) =>
  void window.dispatchEvent(new CustomEvent<StartChatRequest>(START_CHAT_EVENT, { detail: request }));
