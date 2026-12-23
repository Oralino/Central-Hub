import assert from "node:assert/strict";
import { test } from "node:test";
import { checkedAgo, toolStateView } from "../../src/settings/toolUpdate.ts";
import type { ToolSetupStatus, ToolUpdate } from "../../src/settings/api.ts";

const update = (u: Partial<ToolUpdate>): ToolUpdate => ({
  state: "unknown",
  installed: "1.0.0",
  latest: null,
  message: null,
  checkedAt: null,
  ...u,
});
const tool = (t: Partial<ToolSetupStatus>): ToolSetupStatus => ({
  id: "codex",
  label: "Codex CLI",
  installed: true,
  path: "C:\\x\\codex.cmd",
  source: "detected",
  version: "codex-cli 1.0.0",
  install: null,
  installing: false,
  update: update({}),
  ...t,
});
const view = (u: Partial<ToolUpdate>, auto = true) => toolStateView(tool({ update: update(u) }), auto, 600_000);

test("an up to date tool says when it was checked", () => {
  const v = view({ state: "upToDate", latest: "1.0.0", checkedAt: 300_000 });
  assert.deepEqual([v.badge, v.detail, v.canUpdate], ["Up to date", "Version 1.0.0 · checked 5 min ago", false]);
});

test("a waiting update names both versions and the reason", () => {
  const v = view({ state: "waiting", latest: "1.1.0", message: "Updates when Central is done with it (1 running)." });
  assert.equal(v.detail, "1.0.0 → 1.1.0 · Updates when Central is done with it (1 running).");
  assert.equal(v.canUpdate, false);
});

test("a failed update can be started by hand and only promises a retry when automatic", () => {
  const u = { state: "failed", latest: "1.1.0", message: "npm error." } as const;
  assert.match(view(u).detail, /npm error\. · Central tries again/);
  assert.doesNotMatch(view(u, false).detail, /tries again/);
  assert.equal(view(u, false).canUpdate, true);
});

test("missing, installing and source-less tools don't offer an update", () => {
  const badge = (t: Partial<ToolSetupStatus>) => toolStateView(tool(t), true, 0);
  assert.equal(badge({ installed: false, version: null }).badge, "Not found");
  assert.equal(badge({ installing: true }).badge, "Installing…");
  const strata = badge({ update: null, version: "strata 0.3.0 (python 3.12.1)" });
  assert.equal(strata.detail, "Version 0.3.0 · No update source, so it is updated by hand.");
});

test("check times are rounded down", () => {
  assert.equal(checkedAgo(0, 59_000), "checked just now");
  assert.equal(checkedAgo(0, 7_300_000), "checked 2 h ago");
});

test("a broken install says why an update is offered", () => {
  const t = tool({
    version: null,
    update: update({ state: "available", installed: null, latest: "1.1.0", message: "Part of it is missing." }),
  });
  const v = toolStateView(t, true, 0);
  assert.deepEqual([v.detail, v.canUpdate], ["Version unknown · Part of it is missing.", true]);
});
