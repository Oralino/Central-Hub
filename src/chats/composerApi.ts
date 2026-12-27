// Composer commands (T-089): skills and commands for `/`, files for `@`, and attachment saving.
// Real Tauri commands in the app, small samples in a plain browser (`npm run dev`). Kept out of
// api.ts and devMock.ts so the chat contract files stay untouched.
import { invoke } from "@tauri-apps/api/core";

export interface ComposerCommand {
  /** Without the leading slash; a sub folder of `commands/` is joined with ":". */
  name: string;
  kind: "skill" | "command";
  scope: "user" | "project";
  description: string;
}

export interface ChatFile {
  /** Relative to the chat folder, with "/" separators. */
  path: string;
  modifiedMs: number;
}

export interface ChatFiles {
  files: ChatFile[];
  truncated: boolean;
}

export interface SavedAttachment {
  /** Relative to the chat folder, with "/" separators. */
  path: string;
  bytes: number;
}

const real = {
  listCommands: (folder: string | null) => invoke<ComposerCommand[]>("list_composer_commands", { folder }),
  listFiles: (folder: string) => invoke<ChatFiles>("list_chat_files", { folder }),
  saveAttachment: (folder: string, name: string, data: Uint8Array) =>
    invoke<SavedAttachment>("save_chat_attachment", data, {
      headers: { "x-folder": encodeURIComponent(folder), "x-name": encodeURIComponent(name) },
    }),
  /** Deletes a file `saveAttachment` saved (the chip's remove button). */
  deleteAttachment: (folder: string, path: string) => invoke<void>("delete_chat_attachment", { folder, path }),
};

const ago = (minutes: number) => Date.now() - minutes * 60_000;

const mock: typeof real = {
  listCommands: () =>
    Promise.resolve<ComposerCommand[]>([
      { name: "review", kind: "skill", scope: "user", description: "Review the current diff" },
      { name: "security-review", kind: "skill", scope: "user", description: "" },
      { name: "deploy", kind: "command", scope: "project", description: "Deploy to staging" },
    ]),
  listFiles: () =>
    Promise.resolve<ChatFiles>({
      files: [
        { path: "src/billing/webhooks.ts", modifiedMs: ago(20) },
        { path: "src/billing/webhooks.test.ts", modifiedMs: ago(90) },
        { path: "src/api/routes.ts", modifiedMs: ago(2 * 24 * 60) },
        { path: "src/billing/queue.ts", modifiedMs: ago(3 * 24 * 60) },
        { path: "README.md", modifiedMs: ago(9 * 24 * 60) },
        { path: "package.json", modifiedMs: ago(11 * 24 * 60) },
      ],
      truncated: false,
    }),
  saveAttachment: (_folder, name, data) =>
    Promise.resolve({ path: `.hub-attachments/${Date.now()}-${name}`, bytes: data.length }),
  deleteAttachment: () => Promise.resolve(),
};

export const composerApi: typeof real = !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? real : mock;
