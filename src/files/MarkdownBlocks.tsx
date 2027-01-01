// The table and chart blocks of a Markdown reply (T-089), plugged into ui/Markdown.tsx. A table
// is drawn in a TableFrame (wrapping cells, right-aligned numbers, sticky header, sideways scroll
// inside its frame, Copy table and Download CSV). A ```chart fence becomes a Chart, or, when its
// data is invalid, the table it could read and a short note. A ```question fence becomes a
// question card (T-121), and a Mermaid xychart a Chart.
import {
  Children,
  cloneElement,
  createContext,
  isValidElement,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentPropsWithoutRef,
  type ReactElement,
  type ReactNode,
} from "react";
import { Button } from "../ui/Button";
import { Callout } from "../ui/Callout";
import { Menu, useMenuClose } from "../ui/Menu";
import { useChatFolder } from "./folderContext";
import { hasHiddenChars, SHELL_LANGS } from "./runnable";
import { Chart } from "../ui/Chart";
import { CodeText } from "./CodeText";
import { TableFrame, Td as UiTd, Th as UiTh } from "../ui/TableFrame";
import { useToast } from "../ui/Toast";
import { api } from "../artifacts/client";
import { mermaidChart, parseChart } from "./charts";
import { QuestionFence } from "./QuestionFence";
import { columnCount, csvFileName, numericColumns, toCsv, toTsv } from "./tables";

interface HastNode {
  type: string;
  tagName?: string;
  value?: string;
  children?: HastNode[];
}

const hastText = (n: HastNode): string =>
  n.type === "text" ? (n.value ?? "") : (n.children ?? []).map(hastText).join("");

/** Header row and body rows of a react-markdown table node, as plain text. */
export function tableRows(node: HastNode | undefined): { header: string[]; body: string[][] } {
  const header: string[] = [];
  const body: string[][] = [];
  const rowsOf = (section: HastNode) =>
    (section.children ?? [])
      .filter((r) => r.tagName === "tr")
      .map((r) =>
        (r.children ?? []).filter((c) => c.tagName === "th" || c.tagName === "td").map((c) => hastText(c).trim()),
      );
  for (const section of node?.children ?? []) {
    if (section.tagName === "thead") rowsOf(section).forEach((r, i) => (i === 0 ? header.push(...r) : body.push(r)));
    else if (section.tagName === "tbody") body.push(...rowsOf(section));
  }
  return { header, body };
}

const NumericCols = createContext<boolean[]>([]);

export function TableBlock({ node, children }: { node?: HastNode; children?: ReactNode }) {
  const toast = useToast();
  const { header, body } = useMemo(() => tableRows(node), [node]);
  const cols = Math.max(header.length, columnCount(body));
  const numeric = useMemo(() => numericColumns(body, cols), [body, cols]);
  const all = [header, ...body];
  return (
    <NumericCols.Provider value={numeric}>
      <TableFrame
        onCopy={async () => {
          try {
            await navigator.clipboard.writeText(toTsv(all));
            toast.show({ tone: "success", message: "Table copied" });
          } catch {
            toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." });
          }
        }}
        onDownload={async () => {
          try {
            const saved = await api.download(
              csvFileName(header[0] ? `table-${header.join("-")}` : undefined),
              toCsv(all),
            );
            if (saved) toast.show({ tone: "success", message: "Saved the table as CSV" });
          } catch (e) {
            toast.show({ tone: "danger", message: `Couldn't save the file: ${String(e)}` });
          }
        }}
      >
        {children}
      </TableFrame>
    </NumericCols.Provider>
  );
}

/** Tells each cell of the row which column it is in, for right-aligning numbers. */
export function TableRow({ children }: { children?: ReactNode }) {
  let i = 0;
  return (
    <tr>
      {Children.map(children, (c) =>
        isValidElement(c) ? cloneElement(c as ReactElement<{ colIndex?: number }>, { colIndex: i++ }) : c,
      )}
    </tr>
  );
}

type CellProps<T extends "th" | "td"> = ComponentPropsWithoutRef<T> & { colIndex?: number; node?: unknown };

function useNumeric(colIndex: number | undefined, style: React.CSSProperties | undefined) {
  const cols = useContext(NumericCols);
  return style?.textAlign === "right" || (colIndex !== undefined && cols[colIndex] === true);
}

export function MdTh({ colIndex, style, children }: CellProps<"th">) {
  const numeric = useNumeric(colIndex, style);
  return <UiTh numeric={numeric}>{children}</UiTh>;
}

export function MdTd({ colIndex, style, children }: CellProps<"td">) {
  const numeric = useNumeric(colIndex, style);
  return <UiTd numeric={numeric}>{children}</UiTd>;
}

/** True while a reply is still arriving: its code may be half written, so Run stays hidden. */
export const StreamingReply = createContext(false);

/** A fenced block: a chart for ```chart, otherwise a code box with Copy and (for shell code) Run. */
export function PreBlock({ children, plain }: { children?: ReactNode; plain: (children: ReactNode) => ReactNode }) {
  const only = Children.toArray(children)[0];
  if (isValidElement(only)) {
    const props = only.props as { className?: string; children?: ReactNode };
    if (props.className === "language-chart")
      return <ChartBlock source={String(props.children ?? "").trim()} plain={plain(children)} />;
    // A question card (T-121), whichever model asked.
    if (props.className === "language-question")
      return <QuestionBlock source={String(props.children ?? "").trim()} plain={plain(children)} />;
    // A Mermaid xychart some models write for a chart (T-121): drawn like a ```chart block.
    if (props.className === "language-mermaid") {
      const chart = mermaidChart(String(props.children ?? ""));
      if (chart?.ok) return <Chart spec={chart.spec} />;
    }
    const lang = /^language-(.+)$/.exec(props.className ?? "")?.[1]?.toLowerCase() ?? "";
    const code = String(props.children ?? "").replace(/\n$/, "");
    if (code.trim()) return <CodeBox lang={lang} code={code} />;
  }
  return <>{plain(children)}</>;
}

/** The code box of a reply: language name, Copy, Run (shell blocks, inside a chat folder), and the
 * coloured code (T-220). */
function CodeBox({ lang, code }: { lang: string; code: string }) {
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
      <pre data-find-unit="" className="overflow-x-auto px-3.5 py-3 font-mono text-[12.5px] leading-[1.55] text-text">
        <CodeText code={code} lang={lang} streaming={streaming} />
      </pre>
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

function QuestionBlock({ source, plain }: { source: string; plain: ReactNode }) {
  const streaming = useContext(StreamingReply);
  return <QuestionFence source={source} streaming={streaming} plain={plain} />;
}

function ChartBlock({ source, plain }: { source: string; plain: ReactNode }) {
  const parsed = useMemo(() => parseChart(source), [source]);
  if (parsed.ok) return <Chart spec={parsed.spec} />;
  return (
    <div className="my-3 min-w-0 space-y-2 font-sans">
      <Callout tone="info">{parsed.reason}</Callout>
      {parsed.table ? (
        <TableFrame>
          <thead>
            <tr>
              {parsed.table[0].map((h, i) => (
                <UiTh key={i} numeric={i > 0}>
                  {h}
                </UiTh>
              ))}
            </tr>
          </thead>
          <tbody>
            {parsed.table.slice(1).map((r, ri) => (
              <tr key={ri}>
                {r.map((c, ci) => (
                  <UiTd key={ci} numeric={ci > 0}>
                    {c}
                  </UiTd>
                ))}
              </tr>
            ))}
          </tbody>
        </TableFrame>
      ) : (
        plain
      )}
    </div>
  );
}
