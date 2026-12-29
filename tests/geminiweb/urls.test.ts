import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { displayGeminiUrl, isGeminiLogin, isGoogleSignInRejected } from "../../src/geminiweb/urls.ts";

describe("geminiweb URL helpers", () => {
  it("recognises Google sign-in pages only on https accounts.google.com", () => {
    assert.equal(isGeminiLogin("https://accounts.google.com/v3/signin/identifier"), true);
    assert.equal(
      isGeminiLogin("https://accounts.google.com/ServiceLogin?continue=https://gemini.google.com/app"),
      true,
    );
    assert.equal(isGeminiLogin("https://gemini.google.com/app"), false);
    assert.equal(isGeminiLogin("http://accounts.google.com/v3/signin"), false);
    assert.equal(isGeminiLogin("https://accounts.google.com.evil.com/"), false);
    assert.equal(isGeminiLogin(""), false);
  });

  it("recognises Google's rejected-browser sign-in URLs", () => {
    assert.equal(isGoogleSignInRejected("https://accounts.google.com/v3/signin/rejected?dsh=abc"), true);
    assert.equal(isGoogleSignInRejected("https://accounts.google.com/signin/rejected"), true);
    assert.equal(isGoogleSignInRejected("https://accounts.google.com/DeniedSigninRejected"), true);
    assert.equal(isGoogleSignInRejected("https://accounts.google.com/v3/signin/identifier"), false);
    assert.equal(isGoogleSignInRejected("https://gemini.google.com/signin/rejected"), false);
  });

  it("formats toolbar display addresses without scheme or query strings", () => {
    assert.equal(displayGeminiUrl(""), "gemini.google.com/app");
    assert.equal(displayGeminiUrl("https://gemini.google.com/app/12345?hl=en#top"), "gemini.google.com/app/12345");
    assert.equal(displayGeminiUrl("https://gemini.google.com/"), "gemini.google.com");
    assert.equal(
      displayGeminiUrl("https://accounts.google.com/v3/signin/identifier?foo=bar"),
      "accounts.google.com/v3/signin/identifier",
    );
    assert.equal(displayGeminiUrl("about:blank"), "gemini.google.com/app");
  });
});
