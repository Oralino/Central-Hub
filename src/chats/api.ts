// Contract between the sidebar's project tree / chat view and the Rust `chats` module (T-009).
// Mirrors src-tauri/src/chats/model.rs. The index carries titles, times and folders only;
// message text arrives only in a Transcript, loaded when the owner opens that chat.
import { invoke } from "@tauri-apps/api/core";

export type ChatTool = "claudeCode" | "antigravity" | "codex";

export interface ChatSummary {
  tool: ChatTool;
  /** The tool's own id (Claude Code session id, Antigravity conversation id) */
  id: string;
  title: string;
  /** Folder the chat ran in; null for chats with no folder */
  folder: string | null;
  /** Last activity, Unix milliseconds */
  updatedMs: number;
}

export interface ToolGroup {
  tool: ChatTool;
  /** Newest first */
  chats: ChatSummary[];
}

export interface Folder {
  /** Stable key (lowercase path); used for the remembered open state */
  key: string;
  path: string;
  name: string;
  updatedMs: number;
  tools: ToolGroup[];
}

export interface ChatToolStatus {
  tool: ChatTool;
  installed: boolean;
  chats: number;
}

export interface ChatIndex {
  /** Newest activity first */
  folders: Folder[];
  /** Chats with no folder, newest first */
  loose: ChatSummary[];
  tools: ChatToolStatus[];
  warnings: string[];
}

export type Role = "user" | "assistant" | "tool";

export interface Message {
  role: Role;
  /** For tool steps, the tool name only */
  text: string;
}

export interface Transcript {
  tool: ChatTool;
  id: string;
  title: string;
  folder: string | null;
  /** False when the hub can't read this tool's history (Antigravity) */
  historyAvailable: boolean;
  messages: Message[];
  /** True when older messages were left out */
  truncated: boolean;
}

/** Identifies a chat across tools. */
export interface ChatRef {
  tool: ChatTool;
  id: string;
}

export const chatKey = (c: ChatRef) => `${c.tool}:${c.id}`;

export const listChats = () => invoke<ChatIndex>("list_chats");
export const loadTranscript = (tool: ChatTool, id: string) => invoke<Transcript>("load_transcript", { tool, id });
