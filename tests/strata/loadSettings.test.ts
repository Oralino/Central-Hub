import assert from "node:assert/strict";
import { test } from "node:test";
import type { StrataModel } from "../../src/strata/api.ts";
import { fitTo, freshLoad, loadSentence, memorySentence, sameLoad } from "../../src/strata/loadSettings.ts";

const model: StrataModel = {
  id: "big",
  family: "f",
  familyTitle: "F",
  model: "Q4",
  needVramGb: 16,
  needRamGb: 16,
  fitGb: 31.6,
  images: false,
  loop: true,
};

test("the load settings read as one sentence", () => {
  const load = freshLoad("big");
  assert.equal(loadSentence(load), "Asks you before it loads, with 64K context, leaving room for your work.");
  const all = {
    auto: true,
    options: { ...load.options, context: "128k", leaveRoom: false, loop: true, vision: true },
  } as const;
  assert.equal(
    loadSentence(all),
    "Loads by itself when a chat needs it, with 128K context, at full performance, looping twice, reading pictures.",
  );
});

test("settings a model can't use are dropped, and only real changes count", () => {
  const load = freshLoad("small");
  const wanted = { ...load, options: { ...load.options, loop: true, vision: true } };
  assert.deepEqual(fitTo(model, wanted).options, { ...load.options, id: "big", loop: true, vision: false });
  assert.equal(sameLoad(load, freshLoad("small")), true);
  assert.equal(sameLoad(load, { ...load, auto: true }), false);
  assert.equal(sameLoad(load, wanted), false);
});

test("memory says what is needed and free, also without a graphics card", () => {
  const memory = { gpus: [{ name: "a", totalMb: 16384, freeMb: 1126 }], gpuNote: null, ramTotalMb: 0, ramFreeMb: 9421 };
  assert.equal(memorySentence(model, null), "Needs 32 GB of memory.");
  assert.equal(
    memorySentence(model, memory),
    "Needs 32 GB of memory. Free now: 1.1 GB of graphics memory and 9.2 GB of RAM.",
  );
  assert.equal(
    memorySentence(model, { ...memory, gpus: [], gpuNote: "No card found." }),
    "Needs 32 GB of memory. Free now: 9.2 GB of RAM. No card found.",
  );
});
