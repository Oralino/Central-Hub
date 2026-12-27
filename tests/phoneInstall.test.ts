// Unit tests for adding a phone by QR code (T-192): the install route and Chrome's install offer.
import assert from "node:assert/strict";
import { test } from "node:test";
import { install, listenForInstallOffer } from "../src/phone/install.ts";
import { readRoute } from "../src/phone/routes.ts";

test("a pairing link and #/install open the install screen", () => {
  assert.deepEqual(readRoute("#pair=ABCD2345"), { screen: "install" });
  assert.deepEqual(readRoute("#/install"), { screen: "install" });
});

test("other addresses still open Home", () => {
  assert.deepEqual(readRoute("#/home"), { screen: "home" });
  assert.deepEqual(readRoute(""), { screen: "home" });
  assert.deepEqual(readRoute("#/nonsense"), { screen: "home" });
});

test("Chrome's install offer is held back for Central's own button", () => {
  const listeners = new Map<string, (event: unknown) => void>();
  Object.assign(globalThis, {
    window: {
      addEventListener: (type: string, fn: (event: unknown) => void) => listeners.set(type, fn),
    },
  });
  listenForInstallOffer();
  let prevented = false;
  listeners.get("beforeinstallprompt")?.({
    preventDefault: () => {
      prevented = true;
    },
  });
  assert.equal(prevented, true);
});

test("install asks once and says whether the owner accepted", async () => {
  for (const outcome of ["accepted", "dismissed"] as const) {
    let prompts = 0;
    const offer = {
      prompt: async () => {
        prompts += 1;
        return { outcome };
      },
    } as unknown as Parameters<typeof install>[0];
    assert.equal(await install(offer), outcome === "accepted");
    assert.equal(prompts, 1);
  }
});
