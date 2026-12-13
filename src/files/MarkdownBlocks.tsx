// The fenced code blocks of a Markdown reply (T-089), plugged into ui/Markdown.tsx: a code box with
// the language, Copy, and Run for shell code inside a chat folder.
import {
  Children,
  createContext,
  isValidElement,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Button } from "../ui/Button";
import { Menu, useMenuClose } from "../ui/Menu";
import { useToast } from "../ui/Toast";
import { useChatFolder } from "./folderContext";
import { hasHiddenChars, SHELL_LANGS } from "./runnable";

/** True while a reply is still arriving: its code may be half written, so Run stays hidden. */
export const StreamingReply = createContext(false);

/** A fenced block: a code box with Copy and (for shell code) Run. */
export function PreBlock({ children, plain }: { children?: ReactNode; plain: (children: ReactNode) => ReactNode }) {
  const only = Children.toArray(children)[0];
  if (isValidElement(only)) {
    const props = only.props as { className?: string; children?: ReactNode };
    const lang = /^language-(.+)$/.exec(props.className ?? "")?.[1]?.toLowerCase() ?? "";
    const code = String(props.children ?? "").replace(/\n$/, "");
    if (code.trim())
      return (
        <CodeBox lang={lang} code={code}>
          {children}
        </CodeBox>
      );
  }
  return <>{plain(children)}</>;
}

/** The code box of a reply: language name, Copy, and Run (shell blocks, inside a chat folder). */
function CodeBox({ lang, code, children }: { lang: string; code: string; children: ReactNode }) {
  const folder = useChatFolder();
  const toast = useToast();
  const [copied, setCopied] = useState(false);
  const streaming = useContext(StreamingReply);
  const canRun = SHELL_LANGS.has(lang) && !!folder && !streaming && !hasHiddenChars(code);
  return (
    <div className="my-3 overflow-hidden rounded-lg border border-line bg-surface-sunk">
      <div className="flex h-9 items-center gap-1 border-b border-line pr-1.5 pl-3.5 font-sans text-[12px] text-text-muted">
        <span className="flex-1 truncate">{lang || "code"}</span>
        <Button
          variant="ghost"
          size="sm"
          icon={copied ? "check" : "copy"}
          onClick={() => {
            void navigator.clipboard
              ?.writeText(code)
              .then(() => {
                setCopied(true);
                setTimeout(() => setCopied(false), 1500);
              })
              .catch(() =>
                toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." }),
              );
          }}
        >
          {copied ? "Copied" : "Copy"}
        </Button>
        {canRun && (
          <Menu
            label="Run in the terminal"
            placement="bottom-end"
            width={260}
            trigger={(trigger) => (
              <Button {...trigger} variant="ghost" size="sm" icon="play">
                Run
              </Button>
            )}
          >
            <RunConfirm
              onRun={() =>
                void import("../terminal/sessions")
                  .then((m) => m.runInTerminal(folder, code))
                  .then((r) => {
                    const why = RUN_FAILURE[r];
                    if (why) toast.show({ tone: "danger", message: why });
                  })
              }
            />
          </Menu>
        )}
      </div>
      <pre className="overflow-x-auto px-3.5 py-3 font-mono text-[12.5px] leading-[1.55] text-text">{children}</pre>
    </div>
  );
}

const RUN_FAILURE: Record<string, string | undefined> = {
  busy: "The terminal is busy with another command. Wait for it, then press Run again.",
  failed: "The terminal didn't start. Open its tab to see why.",
  refused: "This code holds characters that aren't shown, so it won't run.",
};

/** The small "are you sure" inside the Run popover. Nothing runs until Run is pressed. */
function RunConfirm({ onRun }: { onRun: () => void }) {
  const close = useMenuClose();
  const cancel = useRef<HTMLButtonElement>(null);
  // Cancel has focus, so a held or doubled Enter on the Run button can never confirm the run; Esc closes.
  useEffect(() => {
    const frame = requestAnimationFrame(() => cancel.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <div className="font-sans">
      <p className="px-2 py-1.5 text-[13px] font-medium text-text">Run in the terminal?</p>
      <div className="flex justify-end gap-2 px-2 pt-1 pb-1.5">
        <Button ref={cancel} size="sm" onClick={() => close?.()}>
          Cancel
        </Button>
        <Button
          size="sm"
          variant="primary"
          onClick={() => {
            close?.();
            onRun();
          }}
        >
          Run
        </Button>
      </div>
    </div>
  );
}
