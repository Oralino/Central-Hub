// Settings › Rules (T-133): the owner's global rules (a linked file, typed text, or both) and
// whether each project's rule files go to every agent. The core reads the files for each reply
// (src-tauri/src/rules) and never edits them.
import { useEffect, useId, useState } from "react";
import { formatTokens } from "../lib/format";
import { Badge, Button, Callout, SectionHeader, Toggle, textareaClass } from "../ui";
import type { RulesOverview, RulesSettings } from "./api";
import { MAX_EXTRA_RULES_CHARS, errorText } from "./api";
import { api } from "./client";

export function RulesSettingsPage({
  value,
  onChange,
}: {
  value: RulesSettings;
  onChange: (next: RulesSettings) => void;
}) {
  const { globalFile } = value;
  const [loaded, setLoaded] = useState<{ file: string; overview?: RulesOverview; error?: string } | null>(null);
  const [suggested, setSuggested] = useState<string[]>([]);
  const [draft, setDraft] = useState(value.extra);
  const extraId = useId();

  useEffect(() => {
    let alive = true;
    api.suggestedRuleFiles().then(
      (files) => alive && setSuggested(files),
      () => {},
    );
    return () => void (alive = false);
  }, []);
  useEffect(() => {
    if (!globalFile) return;
    let alive = true;
    api.getRulesOverview(globalFile).then(
      (overview) => alive && setLoaded({ file: globalFile, overview }),
      (e: unknown) => alive && setLoaded({ file: globalFile, error: errorText(e) }),
    );
    return () => void (alive = false);
  }, [globalFile]);
  // A refused save puts the old text back.
  useEffect(() => setDraft(value.extra), [value.extra]);

  // Never the last file's sections while the new one loads.
  const current = loaded && loaded.file === globalFile ? loaded : null;
  const overview = current?.overview;
  const link = (file: string | null) => onChange({ ...value, globalFile: file });
  const pick = () => void api.pickRulesFile().then((file) => file && link(file));
  const tooLong = draft.length > MAX_EXTRA_RULES_CHARS;

  return (
    <section className="flex flex-col gap-5">
      <div className="flex flex-col gap-3">
        <div>
          <SectionHeader title="Global rules" />
          <p className="mt-1.5 text-[11px] text-text-muted">
            Sent to every agent in every project: Claude, Gemini, GPT, local and API models, their subagents and
            build-job workers. A plain chat (Text only) has no tools and gets none.
          </p>
        </div>
        <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
          <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 p-3.5">
            <div className="min-w-0 flex-1">
              <div className="text-[13px] text-text">Linked file</div>
              {globalFile ? (
                <div className="truncate font-mono text-[11px] text-text-muted" title={globalFile}>
                  {overview?.label ?? globalFile}
                  {overview?.state === "sent" && `, ${formatTokens(overview.tokens)} tok, read for each reply`}
                </div>
              ) : (
                <div className="text-[11px] text-text-muted">
                  Link a rules file you already have. Central reads it for each reply and never edits it.
                </div>
              )}
            </div>
            <Button size="sm" variant="secondary" onClick={pick}>
              {globalFile ? "Change file" : "Choose file"}
            </Button>
            {globalFile && (
              <Button size="sm" variant="secondary" onClick={() => link(null)}>
                Unlink file
              </Button>
            )}
          </div>

          {!globalFile && suggested.length > 0 && (
            <div className="flex flex-col items-start gap-1.5 p-3.5">
              <div className="text-[11px] text-text-muted">Found on this PC</div>
              {suggested.map((file) => (
                <Button key={file} size="sm" variant="ghost" className="-ml-2.75" onClick={() => link(file)}>
                  Link <span className="font-mono">{file}</span>
                </Button>
              ))}
            </div>
          )}

          {(current?.error || (overview && overview.state !== "sent")) && (
            <div className="p-3.5">
              <Callout tone="warning">
                {current?.error ??
                  (overview?.state === "missing"
                    ? "File not found. Chats start without these rules until you link the file again."
                    : "This file can't be read: it is over 512 KB or isn't text. Chats start without these rules.")}
              </Callout>
            </div>
          )}

          {overview && overview.sections.length > 0 && (
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr className="text-[11px] text-text-muted">
                  <th className="px-3.5 py-2 font-normal">Section</th>
                  <th className="px-3.5 py-2 font-normal">Size</th>
                  <th className="px-3.5 py-2 font-normal">Sent to</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line border-t border-line">
                {overview.sections.map((s, i) => (
                  <tr key={i}>
                    <td className="px-3.5 py-2 wrap-anywhere text-text">{s.title}</td>
                    <td className="px-3.5 py-2 font-mono whitespace-nowrap text-text-muted tabular-nums">
                      {formatTokens(s.tokens)} tok
                    </td>
                    <td className="px-3.5 py-2 whitespace-nowrap text-text-secondary">
                      {s.mainOnly ? <Badge>Main agent only</Badge> : "All agents"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          <div className="p-3.5">
            <div className="text-[13px] text-text">Keep a section from subagents</div>
            <div className="text-[11px] text-text-muted">
              Put <code className="font-mono">{"<!-- main agent only -->"}</code> under its heading. Works in project
              files too, except the ones Antigravity loads itself.
            </div>
          </div>

          <div className="flex flex-col gap-2 p-3.5">
            <div>
              <label htmlFor={extraId} className="text-[13px] text-text">
                Extra rules
              </label>
              <div id={`${extraId}-note`} className={`text-[11px] ${tooLong ? "text-danger" : "text-text-muted"}`}>
                {tooLong
                  ? `Up to ${MAX_EXTRA_RULES_CHARS.toLocaleString("en-US")} characters. Put longer rules in a file and link it.`
                  : "Sent after the linked file. Saved when you leave the box."}
              </div>
            </div>
            <textarea
              id={extraId}
              rows={4}
              value={draft}
              aria-describedby={`${extraId}-note`}
              aria-invalid={tooLong || undefined}
              placeholder="Always use British spelling."
              onChange={(e) => setDraft(e.target.value)}
              onBlur={() => !tooLong && draft !== value.extra && onChange({ ...value, extra: draft })}
              className={`${textareaClass} resize-y`}
            />
          </div>
        </div>
      </div>

      <div className="flex flex-col gap-3">
        <div>
          <SectionHeader title="Project rules" />
          <p className="mt-1.5 text-[11px] text-text-muted">
            Used together with your global rules. If they disagree, the project's rules win.
          </p>
        </div>
        <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-surface-card p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] text-text">Send the project's rule files to every agent</div>
            <div className="text-[11px] text-text-muted">
              AGENTS.md, CLAUDE.md and GEMINI.md, whichever the project has, reach every agent. Off: each tool still
              follows the project files it loads itself, such as CLAUDE.md in Claude Code.
            </div>
          </div>
          <Toggle
            checked={value.projectFiles}
            aria-label="Send the project's rule files to every agent"
            onChange={(projectFiles) => onChange({ ...value, projectFiles })}
          />
        </div>
      </div>
    </section>
  );
}
