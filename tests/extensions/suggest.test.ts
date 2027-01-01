import assert from "node:assert/strict";
import { test } from "node:test";
import type { CatalogueEntry, InstallOption, ToolStatus } from "../../src/extensions/api.ts";
import {
  addButtonLabel,
  chatToolSupported,
  chatToolToExtensionTool,
  entryInitial,
  entryMetaLine,
  followUpText,
  initialSelectedTools,
  inToolSignInText,
  isSafeHttpsUrl,
  menuName,
  missingRequiredInputs,
  noServerText,
  optionLabels,
  pickDefaultOption,
  signInWaitText,
  toolChoices,
  trustCopy,
} from "../../src/extensions/suggest.ts";

function opt(p: Partial<InstallOption> & Pick<InstallOption, "id" | "runs">): InstallOption {
  return {
    sse: false,
    inputs: [],
    version: null,
    plugin: null,
    tools: ["claudeCode", "codex", "antigravity"],
    shown: "https://example.com/mcp",
    ...p,
  };
}

function entry(p: Partial<CatalogueEntry> & Pick<CatalogueEntry, "title" | "publisher" | "options">): CatalogueEntry {
  return {
    id: "e1",
    kind: "mcp",
    description: "Desc",
    trust: "publisherChecked",
    sourceUrl: null,
    homepage: null,
    stars: 0,
    topics: [],
    ...p,
  };
}

const statuses: ToolStatus[] = [
  { tool: "claudeCode", installed: true, note: null },
  { tool: "codex", installed: false, note: "Not found" },
  { tool: "antigravity", installed: true, note: null },
  { tool: "grok", installed: true, note: null },
];

test("pickDefaultOption picks the first option supporting the chat tool, else the first option", () => {
  const o1 = opt({ id: "a", runs: "plugin", tools: ["claudeCode"] });
  const o2 = opt({ id: "b", runs: "online", tools: ["codex", "antigravity"] });
  const e = entry({ title: "Supabase", publisher: "supabase.com", options: [o1, o2] });
  assert.equal(pickDefaultOption(e, "codex")?.id, "b");
  assert.equal(pickDefaultOption(e, "claudeCode")?.id, "a");
  assert.equal(chatToolSupported(e, "codex"), true);
  assert.equal(chatToolSupported(entry({ title: "X", publisher: "x", options: [o1] }), "codex"), false);
});

test("optionLabels numbers duplicate runs values", () => {
  const labels = optionLabels([
    opt({ id: "1", runs: "online" }),
    opt({ id: "2", runs: "local" }),
    opt({ id: "3", runs: "online" }),
  ]);
  assert.deepEqual(labels, [
    { id: "1", label: "Runs online (1)" },
    { id: "2", label: "On your PC" },
    { id: "3", label: "Runs online (2)" },
  ]);
});

test("entryMetaLine formats online, local and plugin lines", () => {
  assert.equal(
    entryMetaLine(
      entry({ title: "Supabase", publisher: "supabase.com", options: [opt({ id: "1", runs: "online" })] }),
      "codex",
    ),
    "From supabase.com, runs online",
  );
  assert.equal(
    entryMetaLine(
      entry({ title: "Playwright", publisher: "microsoft", options: [opt({ id: "1", runs: "local" })] }),
      "codex",
    ),
    "From microsoft, runs on your PC",
  );
  assert.equal(
    entryMetaLine(
      entry({
        title: "Vercel",
        publisher: "Vercel",
        options: [opt({ id: "1", runs: "plugin", tools: ["claudeCode"] })],
      }),
      "claudeCode",
    ),
    "From Vercel, Claude Code plugin",
  );
});

test("toolChoices disables uninstalled and unsupported tools with plain reasons", () => {
  const o = opt({ id: "p", runs: "plugin", tools: ["claudeCode"] });
  const choices = toolChoices(o, statuses);
  assert.deepEqual(
    choices.map((c) => [c.tool, c.disabled, c.reason]),
    [
      ["claudeCode", false, null],
      ["codex", true, "Not installed"],
      ["antigravity", true, "Claude Code plugin only"],
      ["grok", true, "Claude Code plugin only"],
    ],
  );
  assert.deepEqual(initialSelectedTools(o, statuses, "claudeCode"), ["claudeCode"]);
  assert.deepEqual(initialSelectedTools(o, statuses, "antigravity"), []);

  const mcp = opt({ id: "m", runs: "online", tools: ["claudeCode", "codex", "antigravity", "grok"] });
  const fromClaude = toolChoices(mcp, statuses, true).find((c) => c.tool === "grok");
  assert.deepEqual(fromClaude, {
    tool: "grok",
    label: "Grok",
    supported: true,
    installed: true,
    disabled: true,
    reason: "Grok gets it from Claude Code",
  });
  assert.deepEqual(initialSelectedTools(mcp, statuses, "grok", true), []);
});

test("followUpText formats one, two and three tools", () => {
  assert.equal(followUpText("Supabase", ["codex"]), "Supabase is added to Codex. Continue with my last request.");
  assert.equal(
    followUpText("Supabase", ["claudeCode", "codex"]),
    "Supabase is added to Claude Code and Codex. Continue with my last request.",
  );
  assert.equal(
    followUpText("Supabase", ["claudeCode", "codex", "antigravity"]),
    "Supabase is added to Claude Code, Codex and Antigravity. Continue with my last request.",
  );
});

test("addButtonLabel, missingRequiredInputs, isSafeHttpsUrl and helpers", () => {
  const onlineNoReq = opt({ id: "1", runs: "online" });
  const onlineReq = opt({
    id: "2",
    runs: "online",
    inputs: [{ key: "KEY", label: "Key", description: null, required: true, secret: true, default: null, choices: [] }],
  });
  assert.equal(addButtonLabel(onlineNoReq, false), "Add and sign in");
  assert.equal(addButtonLabel(onlineNoReq, true), "Add");
  assert.equal(addButtonLabel(onlineReq, false), "Add");
  assert.equal(addButtonLabel(onlineNoReq, false, "unreviewed"), "Add anyway");
  assert.equal(trustCopy("unreviewed").badge, "Not reviewed");
  assert.equal(chatToolSupported(entry({ title: "X", publisher: "x", options: [onlineNoReq] }), null), true);
  assert.deepEqual(
    initialSelectedTools(opt({ id: "1", runs: "online", tools: ["codex", "antigravity"] }), statuses, null),
    ["antigravity"],
  );
  assert.deepEqual(missingRequiredInputs(onlineReq, {}), ["KEY"]);
  assert.deepEqual(missingRequiredInputs(onlineReq, { KEY: "  abc  " }), []);
  assert.equal(isSafeHttpsUrl("https://github.com/a/b"), true);
  assert.equal(isSafeHttpsUrl("http://example.com"), false);
  assert.equal(isSafeHttpsUrl("javascript:alert(1)"), false);
  assert.equal(chatToolToExtensionTool("hub"), null);
  assert.equal(chatToolToExtensionTool("codex"), "codex");
  assert.equal(chatToolToExtensionTool("grok"), "grok");
  assert.equal(entryInitial("supabase"), "S");
  assert.match(inToolSignInText("grok", "linear"), /grok.*\/mcps.*linear/i);
  assert.match(inToolSignInText("antigravity", "linear@p"), /agy.*\/mcp.*linear/i);
});

test("a plugin's sign-in names the place and the server the owner sees (T-214)", () => {
  assert.equal(menuName("linear@antigravity-plugins-partners"), "linear");
  assert.equal(menuName("supabase"), "supabase");
  assert.match(noServerText("Sentry", "codex"), /^Codex doesn't load .* use Sentry itself, add its MCP server/);
  assert.match(signInWaitText("Linear", "codex", true), /connect Linear to ChatGPT/);
  assert.match(signInWaitText("Linear", "codex", false), /sign in to Linear for Codex/);
  assert.match(signInWaitText("linear", "claudeCode", true), /sign in to linear for Claude Code/);
});
