import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  autoStatusText,
  compressionSummary,
  entryStatusText,
  failedEntryCount,
  fieldLabel,
  formatContextWindow,
  keyStatusText,
  latestCheckedAt,
  parseRouterModel,
} from "../../src/providers/display.ts";
import type { AutoItemView, EntryView, KeyView } from "../../src/providers/api.ts";

describe("providers display helpers", () => {
  it("parses router model ids into provider id and model name", () => {
    assert.deepEqual(parseRouterModel("auto"), { entryId: null, modelName: "Auto" });
    assert.deepEqual(parseRouterModel("google/gemini-3.5-flash"), {
      entryId: "google",
      modelName: "gemini-3.5-flash",
    });
    assert.deepEqual(parseRouterModel("openrouter/qwen/qwen3-coder:free"), {
      entryId: "openrouter",
      modelName: "qwen/qwen3-coder:free",
    });
  });

  it("formats context windows and catalog field labels", () => {
    assert.equal(formatContextWindow(1_000_000), "1M");
    assert.equal(formatContextWindow(128_000), "128K");
    assert.equal(formatContextWindow(null), "");
    assert.equal(fieldLabel("account_id"), "Account ID");
    assert.equal(fieldLabel("api_region"), "API region");
  });

  it("summarizes entry, key and auto row states without middle dots", () => {
    const key: KeyView = {
      id: "k1",
      label: "Personal",
      masked: "••••3pdA",
      enabled: true,
      state: "working",
      detail: null,
      checkedAt: 1_700_000_000_000,
      retryAt: null,
    };
    const entry: EntryView = {
      id: "google",
      name: "Google AI Studio",
      enabled: true,
      fields: {},
      keyless: false,
      keys: [key, { ...key, id: "k2", label: "Second" }],
      state: "working",
      detail: null,
      modelCount: 4,
      modelsOn: 3,
      checkedAt: 1_700_000_000_000,
      retryAt: null,
    };
    assert.equal(entryStatusText(entry), "3 models on, 2 keys");
    assert.equal(entryStatusText({ ...entry, enabled: false }), "Off");
    assert.equal(keyStatusText(key), "Working");
    assert.equal(keyStatusText({ ...key, state: "failed", detail: "Key refused" }), "Key refused");
    const auto: AutoItemView = {
      entryId: "google",
      model: "gemini-3.5-flash",
      enabled: true,
      state: "working",
      detail: null,
      next: true,
      retryAt: null,
    };
    assert.equal(autoStatusText(auto), "Next");
    assert.equal(autoStatusText({ ...auto, next: false }), "Ready");
    assert.equal(autoStatusText({ ...auto, enabled: false }), "Off");
    assert.equal(failedEntryCount([entry, { ...entry, id: "cerebras", state: "failed" }]), 1);
    assert.equal(latestCheckedAt([entry, { ...entry, id: "other", checkedAt: 1_700_000_500_000 }]), 1_700_000_500_000);
  });

  it("sums up what compression saved", () => {
    const sum = (savedChars: number, sentChars: number) =>
      compressionSummary({ level: "standard", savedChars, sentChars });
    assert.equal(sum(0, 0).title, "Nothing sent yet");
    assert.equal(sum(0, 4000).title, "0% less sent so far");
    assert.equal(sum(10, 400_000).title, "Under 1% less sent so far");
    assert.equal(sum(1_240_000, 2_020_000).title, "38% less sent so far");
    assert.equal(sum(1_240_000, 2_020_000).detail, "About 310K of 815K tokens left out.");
  });
});
