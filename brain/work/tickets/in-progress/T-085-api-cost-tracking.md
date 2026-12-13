# T-085: Count real API spend everywhere and enforce the cost limit per job and per chat

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-13 (first numbered T-073, which another contributor's tickets also use)
- **GitHub Issue:** -

## Summary
A user chatting on an Anthropic API key saw "API-billed cost $0.00" in Usage while the Anthropic Console showed real spend, and the per-job cost limit looked inactive.

## Cause
1. Claude Code chats recorded no usage at all: only Plain (hub) chats wrote to the usage ledger. Claude Code is the default engine for the "Anthropic API" source, so its API spend never showed. The Claude Code handoff writer on the key didn't record its spend either.
2. Who pays was guessed from the provider name: "Claude Code" always counted as the plan, even when an `ANTHROPIC_API_KEY` in Windows' environment (or a Console login) made Claude Code bill per token.
3. Jobs kept their API cost only in the ledger: `Job.totalUsage` had no cost, so the Jobs "API cost" tile and the job list always showed $0.
4. Every Claude Code worker got the whole job cap as `--max-budget-usd`, chats got no hub-side cap, cache writes were priced as plain input, and OpenAI models were priced at Anthropic's fallback rate.

## Decision
- One usage meter per run (`usage::meter::RunMeter`) for chats, workers, the orchestrator and the handoff writer; `UsageState::record_delta` is the one write path.
- Claude Code's `system/init` `apiKeySource` settles who pays for runs on the owner's sign-in or the saved key (`none`/`claude.ai` = plan, anything else = API key). Never for local gateways (Ollama, Strata, FreeLLMAPI), which hand Claude Code a token of their own.
- Claude Code's `total_cost_usd` is the cost of record. Tokens are priced as they arrive so a limit can stop a run partway; that estimate stays pending (the ledger gets tokens without a cost) until Claude Code reports, so the ledger never takes a cost back. A run that ends without a report records its estimate.
- Since Claude Code 2.1.277 a resumed session's total includes its earlier spend; the last total per session is kept (`session_costs` table) and subtracted. A resumed session the hub never saw keeps the estimate for that run.
- The cost limit applies per job and per chat: 80% notice, stop at 100%, a chat at its cap refuses another reply. Claude Code gets what is left (`limit - spent`, at least $0.01) as `--max-budget-usd`.
- Pricing: Anthropic cache writes at 1.25x input; OpenAI table (gpt-6.x, gpt-5.5, gpt-5.4(-mini), gpt-5.2, gpt-5(-mini), o4-mini) with cached input, from OpenAI's pricing and model pages on 2026-12-13.
- Review fixes (owner, PR #56): a job's cap is checked against the live job cost, which holds every parallel worker's pending estimate; a Claude Code report after estimates already in the ledger adds only the difference; a chat at its cap may still reply on the plan or a local model; the cap counts every session of a conversation across model switches, and a switch gets the remainder as its budget.
- `--max-budget-usd` counts only the run's own spend, not a resumed session's restored total (Claude Code cost-tracking docs), so passing the remainder is right on resumed sessions too.
- Plan, quota and local chats are now recorded as tokens too, so Usage shows more than before for them (no dollars).

## Changes
- Rust: `usage/meter.rs` (new), `usage/{mod,ledger,pricing}.rs`, `providers/{mod,claude_cli,anthropic_api}.rs` (`Usage.cache_write_tokens`, `ProviderEvent::{Billing,Cost,Notice}`), `orchestrator/{engine,driver,launchers,model}.rs`, `chats/{runs,handoff}.rs`, `lib.rs`.
- UI: job cost from `Job.apiCostUsd`; chat shows cost limit notices; Settings > Job limits copy.
- Branch: `fix/T-073-api-cost-tracking` (kept its first name), PR #56

## Verification
- Unit tests: parallel workers against one cap; meter (report without a billing line, billing switch, pending estimate replaced by the report, resumed baseline, unknown baseline, old Claude Code, zeroed report, stopped run), `apiKeySource` mapping, version cutoff, cache-write and OpenAI prices, remaining budget.
- Claude Code 2.1.346 checked by hand: `apiKeySource` is `none` on no sign-in and `ANTHROPIC_API_KEY` with a key in the environment; `claude_code_version` is in `system/init`.
- Not yet run on Windows with a real API key.
