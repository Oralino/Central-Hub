import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  autoStatusText,
  canRankingRowAnswer,
  compressionSummary,
  entryStatusText,
  failedEntryCount,
  fieldLabel,
  formatContextWindow,
  formatOwnLimitSummary,
  formatQuotaCount,
  formatQuotaTokens,
  formatRankingMetric,
  formatRankingScore,
  formatResetTime,
  keyStatusText,
  formatCheckedAt,
  latestCheckedAt,
  mergeOwnLimit,
  parsePositiveWholeNumber,
  parseRouterModel,
  quotaMetricDisplay,
  quotaSinceMs,
  budgetNote,
  budgetRowName,
  budgetRowText,
  budgetTotal,
  quotaSummary,
  rankingHeadline,
  rankingRowState,
  rankingWeightsNote,
} from "../../src/providers/display.ts";
import type {
  AutoItemView,
  EntryView,
  KeyView,
  QuotaBudgetRow,
  QuotaEntryView,
  QuotaLimit,
  RankingRow,
} from "../../src/providers/api.ts";

describe("providers display helpers", () => {
  it("parses router model ids into provider id and model name", () => {
    assert.deepEqual(parseRouterModel("auto"), { entryId: null, modelName: "Central API" });
    assert.deepEqual(parseRouterModel(""), { entryId: null, modelName: "Central API" });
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

  it("computes quota range start timestamps and formats counts, tokens and reset times", () => {
    const sampleNow = new Date(2026, 11, 27, 15, 30, 0).getTime();
    const midnight = new Date(2026, 11, 27, 0, 0, 0).getTime();
    assert.equal(quotaSinceMs("today", sampleNow), midnight);
    assert.equal(quotaSinceMs("30d", sampleNow), sampleNow - 30 * 24 * 60 * 60 * 1000);

    assert.equal(formatQuotaCount(0), "0");
    assert.equal(formatQuotaCount(1_000), "1,000");
    assert.equal(formatQuotaCount(3_160), "3,160");

    assert.equal(formatQuotaTokens(0), "0");
    assert.equal(formatQuotaTokens(950), "950");
    assert.equal(formatQuotaTokens(1_500), "1.5k");
    assert.equal(formatQuotaTokens(18_000), "18k");
    assert.equal(formatQuotaTokens(410_000), "410k");
    assert.equal(formatQuotaTokens(999_600), "1M");
    assert.equal(formatQuotaTokens(1_200_000), "1.2M");
    assert.equal(formatQuotaTokens(2_700_000), "2.7M");

    assert.equal(formatResetTime(null, sampleNow), "");
    const under24h = formatResetTime(sampleNow + 3 * 60 * 60 * 1000, sampleNow);
    assert.ok(under24h.includes(":"), `expected clock time, got "${under24h}"`);
    const over24h = formatResetTime(sampleNow + 5 * 24 * 60 * 60 * 1000, sampleNow);
    assert.ok(!over24h.includes(":") && over24h.length > 0, `expected short date, got "${over24h}"`);
  });

  it("formats quota metric cells across all limit states and clamps bars at 100%", () => {
    const lim = (used: number, limit: number, extra: Partial<QuotaLimit> = {}): QuotaLimit => ({
      used,
      limit,
      period: "day",
      source: "provider",
      ...extra,
    });

    const normal = quotaMetricDisplay("requests", 92, lim(92, 1_000), { showLimits: true });
    assert.equal(`${normal.lead} ${normal.rest}${normal.exhaustedText}`, "92 of 1,000 requests");
    assert.deepEqual(normal.bar, { value: 92, max: 1_000, ariaLabel: "Requests: 92 of 1,000 requests" });

    const usedUp = quotaMetricDisplay("requests", 20, lim(20, 20), { showLimits: true });
    assert.equal(`${usedUp.lead} ${usedUp.rest}${usedUp.exhaustedText}`, "20 of 20 requests, used up");
    assert.equal(usedUp.bar?.value, 20);

    const over = quotaMetricDisplay("tokens", 1_050_000, lim(1_050_000, 1_000_000), { showLimits: true });
    assert.equal(`${over.lead} ${over.rest}${over.exhaustedText}`, "1.1M of 1M tokens, used up");
    assert.equal(over.bar?.value, 1_000_000);
    assert.equal(over.bar?.max, 1_000_000);

    const own = quotaMetricDisplay("requests", 20, lim(20, 50, { source: "owner" }), { showLimits: true });
    assert.equal(`${own.lead} ${own.rest}${own.exhaustedText}`, "20 of 50 requests, your limit");

    const notInPlan = quotaMetricDisplay("requests", 0, lim(0, 0), { showLimits: true });
    assert.equal(notInPlan.lead, "");
    assert.equal(notInPlan.rest, "not in this plan");
    assert.equal(notInPlan.bar, null);

    const noLimit = quotaMetricDisplay("requests", 9, null, { showLimits: true });
    assert.equal(`${noLimit.lead} ${noLimit.rest}`, "9 requests, no limit given");
    assert.equal(noLimit.bar, null);

    const perModel = quotaMetricDisplay("requests", 148, null, { showLimits: true, perModel: true });
    assert.equal(`${perModel.lead} ${perModel.rest}`, "148 requests, limits per model");

    const monthHidden = quotaMetricDisplay("tokens", 410_000, lim(100_000, 200_000), {
      showLimits: false,
      perModel: true,
    });
    assert.equal(`${monthHidden.lead} ${monthHidden.rest}`, "410k tokens");
    assert.equal(monthHidden.bar, null);
  });

  it("summarizes quota headline, remaining counts and total bars for Today and 30 days", () => {
    const entry = (over: Partial<QuotaEntryView>): QuotaEntryView => ({
      id: "p",
      name: "P",
      requests: 0,
      tokens: 0,
      requestLimit: null,
      tokenLimit: null,
      perModel: false,
      resetsAt: null,
      keys: [],
      ownLimits: [],
      ...over,
    });

    const empty = quotaSummary([entry({ id: "a" })], "today");
    assert.equal(empty.title, "Nothing used today");

    const entries: QuotaEntryView[] = [
      entry({ id: "google", requests: 148, tokens: 410_000, perModel: true }),
      entry({
        id: "groq",
        requests: 92,
        tokens: 172_000,
        requestLimit: { used: 92, limit: 1_000, period: "day", source: "provider" },
        tokenLimit: { used: 172_000, limit: 200_000, period: "day", source: "provider" },
      }),
      entry({
        id: "cerebras",
        requests: 148,
        tokens: 310_000,
        requestLimit: { used: 148, limit: 2_400, period: "day", source: "provider" },
        tokenLimit: { used: 310_000, limit: 1_000_000, period: "day", source: "provider" },
      }),
      entry({
        id: "sambanova",
        requests: 12,
        tokens: 290_000,
        tokenLimit: { used: 290_000, limit: 1_500_000, period: "day", source: "provider" },
      }),
      entry({ id: "nvidia", requests: 9, tokens: 18_000 }),
    ];

    const today = quotaSummary(entries, "today");
    assert.equal(today.title, "1.2M tokens used today");
    assert.equal(today.detail, "409 requests over 5 providers.");

    const thirtyDays = quotaSummary(entries, "30d");
    assert.equal(thirtyDays.title, "1.2M tokens used in 30 days");
    assert.equal(thirtyDays.detail, "409 requests over 5 providers.");
  });

  it("dates a check from another day", () => {
    const at = new Date(2026, 11, 27, 19, 4).getTime();
    assert.match(formatCheckedAt(at, new Date(2026, 11, 27, 23, 0).getTime()), /^7:04/);
    assert.match(formatCheckedAt(at, new Date(2026, 11, 28, 1, 0).getTime()), /^Dec 27, 7:04/);
    assert.equal(formatCheckedAt(null), "");
  });

  it("adds up the tokens left and says what they rest on", () => {
    const row = (over: Partial<QuotaBudgetRow>): QuotaBudgetRow => ({
      entryId: "groq",
      entryName: "Groq",
      covers: { model: "gpt-oss-20b" },
      today: { used: 15_000, left: 185_000 },
      month: { used: 15_000, left: 785_000 },
      fullMonth: 6_000_000,
      basis: "published",
      requests: { used: 5, left: 95 },
      backAt: null,
      ...over,
    });
    const known = row({});
    const guess = row({ covers: "freeModels", basis: "estimate", today: { used: 1_000, left: 49_000 } });
    const spent = row({ covers: "key", basis: "estimate", today: { used: 184_000, left: 0 }, backAt: 1 });
    assert.deepEqual(budgetTotal([known, spent], "today"), {
      lead: "185k tokens left",
      rest: "48% of 384k, 199k used",
    });
    assert.equal(budgetTotal([known, guess], "today").lead, "About 234k tokens left");
    assert.equal(budgetTotal([known], "month").lead, "About 785k tokens left");
    assert.match(budgetTotal([row({ today: { used: 1, left: 999_999 } })], "today").rest, /^over 99% of 1M/);
    assert.deepEqual([known, guess, spent].map(budgetRowName), ["gpt-oss-20b", "All free models", "All models"]);
    assert.deepEqual(budgetRowText(known, "today", 0), {
      left: "185k of 200k",
      requests: "95 of 100 requests",
      usedUp: "",
    });
    assert.equal(budgetRowText(guess, "today", 0).left, "about 49k of 50k");
    assert.match(budgetRowText(spent, "today", 0).usedUp, /^Used up, back at /);
    assert.equal(budgetRowText(known, "month", 0).requests, "");
    const note = budgetNote({ rows: [known, guess], unknown: 1, unknownBy: [], notInPlan: 3, checked: "2026-12-28" });
    assert.match(note, /checked Dec 28, 2026\. "About" is .* 1 more model has .* 3 aren't in your plan\.$/);
  });

  it("validates, merges and formats owner limits without middle dots", () => {
    assert.deepEqual(parsePositiveWholeNumber(""), { value: null, error: null });
    assert.deepEqual(parsePositiveWholeNumber(" 1,000 "), { value: 1000, error: null });
    assert.ok(parsePositiveWholeNumber("0").error);
    assert.ok(parsePositiveWholeNumber("-5").error);
    assert.ok(parsePositiveWholeNumber("1.5").error);
    assert.ok(parsePositiveWholeNumber("abc").error);

    const list1 = mergeOwnLimit([], { model: "gemini-3.5-flash", requests: 20, tokens: null });
    const list2 = mergeOwnLimit(list1, { model: null, requests: 50, tokens: 200_000 });
    assert.deepEqual(list2, [
      { model: null, requests: 50, tokens: 200_000 },
      { model: "gemini-3.5-flash", requests: 20, tokens: null },
    ]);
    assert.equal(formatOwnLimitSummary(list2[0]), "50 requests/day, 200k tokens/day");
    assert.equal(formatOwnLimitSummary(list2[1]), "20 requests/day");

    const list3 = mergeOwnLimit(list2, { model: null, requests: null, tokens: null });
    assert.deepEqual(list3, [{ model: "gemini-3.5-flash", requests: 20, tokens: null }]);
  });

  it("formats Central API ranking metrics, scores, states, headlines and weight notes", () => {
    const baseRow: RankingRow = {
      entryId: "google",
      entryName: "Google AI Studio",
      model: "gemini-3.5-flash",
      quality: 0.9,
      reliability: 0.8,
      speed: 0.5,
      quotaLeft: 0.72,
      score: 0.79,
      state: "working",
      detail: null,
      retryAt: null,
      next: false,
    };

    assert.equal(canRankingRowAnswer(baseRow), true);
    assert.equal(canRankingRowAnswer({ ...baseRow, state: "unchecked" }), true);
    assert.equal(canRankingRowAnswer({ ...baseRow, state: "limited" }), false);
    assert.equal(canRankingRowAnswer({ ...baseRow, state: "failed" }), false);
    assert.equal(canRankingRowAnswer({ ...baseRow, state: "off" }), false);

    assert.deepEqual(formatRankingMetric(0.9, "quality"), { text: "90", value: 90 });
    assert.deepEqual(formatRankingMetric(null, "quality"), { text: "None", value: 0 });
    assert.deepEqual(formatRankingMetric(null, "reliability"), { text: "New", value: 0 });
    assert.deepEqual(formatRankingMetric(null, "speed"), { text: "New", value: 0 });
    assert.deepEqual(formatRankingMetric(1.2, "speed"), { text: "100", value: 100 });
    assert.equal(formatRankingScore(0.79), "79");
    assert.equal(formatRankingScore(0.554), "55");

    // State priority order: Next -> limited -> failed -> off -> quotaLeft < 0.2 -> quality null -> unmeasured -> Ready.
    assert.deepEqual(rankingRowState({ ...baseRow, next: true, quality: null }), { status: "done", text: "Next" });

    const retryAt = new Date(2026, 11, 27, 21, 36, 0).getTime();
    const limited = rankingRowState({ ...baseRow, state: "limited", retryAt });
    assert.equal(limited.status, "review");
    assert.ok(limited.text.startsWith("Back at "), `expected "Back at ...", got "${limited.text}"`);
    assert.deepEqual(rankingRowState({ ...baseRow, state: "limited", retryAt: null, detail: "Rate limit" }), {
      status: "review",
      text: "Rate limit",
    });

    assert.deepEqual(rankingRowState({ ...baseRow, state: "failed", detail: "Key refused" }), {
      status: "failed",
      text: "Key refused",
    });
    assert.deepEqual(rankingRowState({ ...baseRow, state: "failed", detail: null }), {
      status: "failed",
      text: "Key refused",
    });
    assert.deepEqual(rankingRowState({ ...baseRow, state: "off" }), { status: "queued", text: "Off" });

    assert.deepEqual(rankingRowState({ ...baseRow, quotaLeft: 0.12, quality: null }), {
      status: "review",
      text: "12% of its quota left",
    });
    assert.deepEqual(rankingRowState({ ...baseRow, quotaLeft: 0.2 }), { status: "done", text: "Ready" });
    assert.deepEqual(rankingRowState({ ...baseRow, quality: null, reliability: null }), {
      status: "queued",
      text: "No public quality score",
    });
    assert.deepEqual(rankingRowState({ ...baseRow, reliability: null }), {
      status: "queued",
      text: "Not measured yet",
    });
    assert.deepEqual(rankingRowState({ ...baseRow, speed: null }), {
      status: "queued",
      text: "Not measured yet",
    });
    assert.deepEqual(rankingRowState(baseRow), { status: "done", text: "Ready" });

    assert.ok(rankingWeightsNote("best").includes("50%") && rankingWeightsNote("best").includes("30%"));
    assert.ok(rankingWeightsNote("fastest").includes("15%") && rankingWeightsNote("fastest").includes("60%"));
    assert.ok(!rankingWeightsNote("best").includes("\u00b7"));
    assert.ok(!rankingWeightsNote("fastest").includes("\u00b7"));

    const bestHead = rankingHeadline("best", [{ ...baseRow, next: true }], []);
    assert.equal(bestHead.title, "Next: gemini-3.5-flash");
    assert.ok(bestHead.subtitle.includes("Central API"));
    assert.equal(rankingHeadline("fastest", [baseRow], []).title, "No model ready right now");

    const autoItem: AutoItemView = {
      entryId: "google",
      model: "gemini-3.5-flash",
      enabled: true,
      state: "working",
      detail: null,
      next: true,
      retryAt: null,
    };
    const orderHead = rankingHeadline("order", [], [autoItem]);
    assert.equal(orderHead.title, "Next: gemini-3.5-flash");
    assert.ok(orderHead.subtitle.includes("Central API") && orderHead.subtitle.includes("quota left"));
  });
});
