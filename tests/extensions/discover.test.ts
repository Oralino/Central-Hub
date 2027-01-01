// Unit tests for pure Discover and Add your own helpers (T-212).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { BrowseItem, CatalogueEntry, InstallOption, Pasted } from "../../src/extensions/api.ts";
import {
  addedToastText,
  installedInLine,
  isFullyInstalled,
  kindLabel,
  needsLine,
  pastedSummary,
  publisherLine,
  supportedTools,
  updatedLabel,
} from "../../src/extensions/discover.ts";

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

test("supportedTools deduplicates across options in display order", () => {
  const e = entry({
    title: "Supabase",
    publisher: "supabase.com",
    options: [
      opt({ id: "a", runs: "online", tools: ["antigravity", "claudeCode"] }),
      opt({ id: "b", runs: "local", tools: ["codex", "claudeCode"] }),
    ],
  });
  assert.deepEqual(supportedTools(e), ["claudeCode", "codex", "antigravity"]);
});

test("isFullyInstalled is true only when every supported tool has the entry installed", () => {
  const e = entry({
    title: "Supabase",
    publisher: "supabase.com",
    options: [opt({ id: "a", runs: "online", tools: ["claudeCode", "codex"] })],
  });
  const none: BrowseItem = { entry: e, installed: [] };
  const partial: BrowseItem = { entry: e, installed: [{ tool: "claudeCode", name: "supabase", enabled: true }] };
  const full: BrowseItem = {
    entry: e,
    installed: [
      { tool: "claudeCode", name: "supabase", enabled: true },
      { tool: "codex", name: "supabase", enabled: false },
    ],
  };
  assert.equal(isFullyInstalled(none), false);
  assert.equal(isFullyInstalled(partial), false);
  assert.equal(isFullyInstalled(full), true);
  assert.equal(
    isFullyInstalled({ entry: entry({ title: "Empty", publisher: "x", options: [] }), installed: [] }),
    false,
  );
});

test("publisherLine adds MCP Registry check only for publisherChecked MCP servers", () => {
  assert.equal(
    publisherLine(
      entry({ title: "Supabase", publisher: "supabase.com", kind: "mcp", trust: "publisherChecked", options: [] }),
    ),
    "supabase.com, name checked by the MCP Registry",
  );
  assert.equal(
    publisherLine(
      entry({ title: "Neon", publisher: "neon.tech", kind: "plugin", trust: "publisherChecked", options: [] }),
    ),
    "neon.tech",
  );
  assert.equal(
    publisherLine(entry({ title: "Helper", publisher: "dev", kind: "mcp", trust: "unreviewed", options: [] })),
    "dev",
  );
});

test("needsLine summarizes required inputs and online sign-in", () => {
  assert.equal(
    needsLine(entry({ title: "Supabase", publisher: "supabase.com", options: [opt({ id: "1", runs: "online" })] })),
    "May ask you to sign in",
  );
  assert.equal(
    needsLine(
      entry({
        title: "Helper",
        publisher: "dev",
        options: [
          opt({
            id: "1",
            runs: "local",
            inputs: [
              {
                key: "DB",
                label: "DATABASE_URL",
                description: null,
                required: true,
                secret: true,
                default: null,
                choices: [],
              },
              {
                key: "OPT",
                label: "Optional",
                description: null,
                required: false,
                secret: false,
                default: null,
                choices: [],
              },
            ],
          }),
        ],
      }),
    ),
    "DATABASE_URL",
  );
  assert.equal(needsLine(entry({ title: "FS", publisher: "mcp", options: [opt({ id: "1", runs: "local" })] })), null);
});

test("installedInLine marks disabled tools as turned off", () => {
  assert.equal(installedInLine([]), null);
  assert.equal(
    installedInLine([
      { tool: "claudeCode", name: "supabase", enabled: true },
      { tool: "antigravity", name: "supabase", enabled: false },
      { tool: "grok", name: "supabase", enabled: true, from: "claudeCode" },
    ]),
    "Claude Code, Antigravity (turned off), Grok (from Claude Code)",
  );
});

test("updatedLabel formats unix seconds relative to now", () => {
  const now = 1_700_000_000_000;
  assert.equal(updatedLabel(null, now), null);
  assert.equal(updatedLabel(Math.floor(now / 1000) - 20, now), "Updated just now");
  assert.equal(updatedLabel(Math.floor(now / 1000) - 7200, now), "Updated 2h ago");
});

test("pastedSummary, kindLabel and addedToastText format plain labels", () => {
  const oneServer: Pasted = {
    entry: entry({ title: "linear", publisher: "Custom", kind: "mcp", options: [] }),
    values: {},
    listed: null,
  };
  const onePlugin: Pasted = {
    entry: entry({ title: "neon", publisher: "Custom", kind: "plugin", options: [] }),
    values: {},
    listed: null,
  };
  assert.equal(pastedSummary([]), "");
  assert.equal(pastedSummary([oneServer]), "Found one server: linear");
  assert.equal(pastedSummary([onePlugin]), "Found one plugin: neon");
  assert.equal(pastedSummary([oneServer, onePlugin]), "Found 2 servers");
  assert.equal(kindLabel("mcp"), "MCP server");
  assert.equal(kindLabel("plugin"), "Plugin");
  assert.equal(addedToastText("Supabase", ["claudeCode", "codex"]), "Added Supabase to Claude Code and Codex");
});
