import assert from "node:assert/strict";
import test from "node:test";
import { billedName, providerBar, providerName, providerText, toProvider } from "../../src/lib/providers.ts";
import { mapStatusToProvider } from "../../src/roster/api.ts";

test("every spelling of a provider id reads as the same provider", () => {
  for (const id of ["claudeCode", "claude_code", "claude-code", "ClaudeCode"])
    assert.equal(toProvider(id), "claudeCode");
  for (const id of ["anthropicApi", "anthropic_api", "anthropic"]) assert.equal(toProvider(id), "anthropicApi");
  for (const id of ["freeLlmApi", "free_llm_api", "freellm"]) assert.equal(toProvider(id), "freellm");
  assert.equal(toProvider("xai"), "grokApi");
  assert.equal(toProvider("agy"), "antigravity");
  assert.equal(toProvider("something else"), null);
});

test("names and colours are the same everywhere, with a $ only where use is billed", () => {
  assert.equal(providerName("openAi"), "OpenAI API");
  assert.equal(billedName("openai"), "OpenAI API $");
  assert.equal(billedName("grok"), "Grok");
  assert.equal(billedName("freeLlmApi"), "Central API");
  assert.equal(billedName("mock"), "mock");
  assert.equal(providerText("xai"), "text-provider-grok");
  assert.equal(providerBar("unknown"), "bg-provider-codex");
});

test("a status id gives a roster kind, and none for what can't be a member", () => {
  assert.equal(mapStatusToProvider("freellm"), "freeLlmApi");
  assert.equal(mapStatusToProvider("claude_code"), "claudeCode");
  assert.equal(mapStatusToProvider("hub"), null);
});
