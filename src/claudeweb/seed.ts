// A prepared first message for the new-chat screen (T-088): Explore and Claude artifacts hand one
// to App, which opens a new chat with the text in the composer and the permission mode set.
// The owner picks the model and folder there with the usual controls and can edit the text.
import type { PermissionMode } from "../chats/api";

export interface ChatSeed {
  text: string;
  /** Null leaves the new-chat screen's own default. */
  mode: PermissionMode | null;
  /** Changes on every hand-off, so the same text can be sent twice. */
  n: number;
}
