// What may be sent to the terminal from a code block's Run button (T-089). The owner approves what
// they can see, so a block holding anything that is not shown (escape sequences, backspaces, a
// bare carriage return, right-to-left overrides, zero-width characters) is never run.

/** Languages whose blocks can be run in the terminal (an untagged block counts as a shell block). */
export const SHELL_LANGS = new Set(["", "powershell", "pwsh", "ps1", "bash", "sh", "zsh", "shell", "cmd", "bat"]);

// C0 and C1 controls except tab and newline; DEL; zero-width and bidi characters; BOM; line/paragraph separators.
/* eslint-disable no-control-regex -- matching control characters is the point */
const HIDDEN = new RegExp(
  "[\\u0000-\\u0008\\u000b-\\u001f\\u007f-\\u009f\\u200b-\\u200f\\u2028-\\u202e\\u2060-\\u2069\\ufeff]",
  "u",
);
/* eslint-enable no-control-regex */

/** True when the code holds characters the code box does not show. */
export function hasHiddenChars(code: string): boolean {
  // A newline is "\n" or "\r\n"; a lone "\r" would be hidden by the code box.
  return HIDDEN.test(code.replace(/\r\n/g, "\n"));
}
