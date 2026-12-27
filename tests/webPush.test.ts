// The phone test's push encryption against the worked example in RFC 8291, appendix A (T-187).
import assert from "node:assert/strict";
import { test } from "node:test";
import { encrypt, isPushService } from "../scripts/phone-test/push.mjs";

test("encrypts the RFC 8291 example to the same bytes", () => {
  const body = encrypt(
    "When I grow up, I want to be a watermelon",
    {
      p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
      auth: "BTBZMqHH6r4Tts7J_aSIgg",
    },
    { privateKey: "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw", salt: "DGv6ra1nlYgDCS1FRnbzlw" },
  );
  assert.equal(
    body.toString("base64url"),
    "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
  );
});

test("only calls known push services", () => {
  assert.ok(isPushService("https://fcm.googleapis.com/fcm/send/abc"));
  assert.ok(isPushService("https://web.push.apple.com/abc"));
  for (const bad of [
    "http://fcm.googleapis.com/x",
    "https://fcm.googleapis.com.evil.test/x",
    "https://evilpush.apple.com/x",
    "https://127.0.0.1/x",
    "https://web.push.apple.com:8080/x",
    "nonsense",
  ])
    assert.ok(!isPushService(bad), bad);
});
