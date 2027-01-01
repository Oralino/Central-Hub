import type { ChatRef, RuleSource } from "../chats/api";
import { api } from "../chats/client";
import { formatTokens } from "../lib/format";
import { countRules } from "../lib/ruleCount";
import { Button, Icon, LedgerRow } from "../ui";
import { openFile } from "../artifacts/store";
import { useChatPanelData } from "./useChatPanelData";

/** What a rule's state means for the agent, in a few words. */
function describe(rule: RuleSource): { text: string; problem: boolean } {
  const size = `${formatTokens(rule.tokens)} tok`;
  switch (rule.state) {
    case "sent":
      return { text: rule.tokens > 0 ? size : "Main agent only", problem: false };
    case "native":
      return { text: `${size} (loaded by the tool itself)`, problem: false };
    case "same":
      return { text: "Same text as another file", problem: false };
    case "near":
      return { text: `Nearly the same as ${rule.like ?? "another file"}, not sent`, problem: false };
    case "missing":
      return { text: "File not found", problem: true };
    case "unreadable":
      return { text: "Can't be read: over 512 KB, not text, or linked from outside the project", problem: true };
  }
}

/** The rule files and texts one agent follows (T-133). Used by ChatRulesRow and the subagent tab. */
export function RulesList({ rules }: { rules: RuleSource[] }) {
  return (
    <ul className="flex flex-col gap-2">
      {rules.map((rule, i) => {
        const { text, problem } = describe(rule);
        const cut = rule.path ? Math.max(rule.path.lastIndexOf("\\"), rule.path.lastIndexOf("/")) : -1;
        const { path } = rule;
        return (
          <li key={`${rule.scope}:${rule.path ?? rule.label}:${i}`} className="flex min-w-0 flex-col text-[12px]">
            {path && rule.state !== "missing" ? (
              <Button
                size="sm"
                variant="ghost"
                title={`Open ${path}`}
                onClick={() => openFile(path.slice(0, cut), path.slice(cut + 1))}
                className="-ml-2.75 max-w-full min-w-0 self-start"
              >
                <span className="truncate font-mono font-normal">{rule.label}</span>
              </Button>
            ) : (
              <span className={`truncate text-text-secondary ${path ? "font-mono" : ""}`} title={path ?? undefined}>
                {rule.label}
              </span>
            )}
            <span className={`flex items-center gap-1.5 text-[11px] ${problem ? "text-warning" : "text-text-muted"}`}>
              {problem && <Icon name="alert" size={12} className="shrink-0" />}
              {rule.scope === "global" ? "Global" : "Project"}, {text}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

/** Rules (T-133): what the open chat's agent is told to follow with each reply. Hidden when there are none. */
export function ChatRulesRow({ chat }: { chat: ChatRef }) {
  const rules = useChatPanelData(chat, api.getChatRules);
  if (!rules || rules.length === 0) return null;
  return (
    <LedgerRow icon="list" label="Rules" value={countRules(rules)} storageKey="hub.ledger.panel.rules">
      <RulesList rules={rules} />
    </LedgerRow>
  );
}
