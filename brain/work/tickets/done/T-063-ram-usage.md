# T-063: Show how much RAM the hub, each agent and local models use

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
The owner wants to see RAM use across the app: the hub itself, each chat reply's agent, each build-job worker and local models (Ollama, Strata), in Usage, in each chat and in Jobs. Mockups approved by the owner on 2026-12-12.

## Decision
- **What is measured:** each process's private working set (`K32GetProcessMemoryInfo`, `PrivateWorkingSetSize`), the figure Task Manager's Memory column and `scripts/measure-ram.ps1` use. Read-only: nothing is started, stopped or changed.
- **Who owns a process:** every agent the hub runs already sits in a Windows Job Object (kill-on-close). `RunningTask` now keeps a reference to it, and `ram::track` registers it (as a `Weak`, so tracking never keeps a process alive) for chat replies, job workers and Strata models the hub started. The job's process list (`JobObjectBasicProcessIdList`) gives the processes. The hub app is its own process tree minus those jobs and minus Ollama; Ollama is found by process name, its loaded models from `/api/ps` (asked at most every 15 s, and only while it runs).
- **Sampling:** one background thread, every 5 s, sends a `ram-sample` event and keeps one hour (720 samples) for the chart (`ram_overview` command). A finished run stays listed one minute so its peak can be read.
- **UI:** Usage > Memory (stat cards, a new StackedArea kit component, process rows); the chat's working line and "Worked for" line; RAM per agent and team total in Jobs. See DESIGN.md "Memory".
- **Rejected:** polling from the UI (one sampler serves every view); `sysinfo` crate (a new dependency for what three Win32 calls do); counting a run's RAM by its process tree (a worker's children can outlive or escape the tree, the Job Object can't).
- **Limits:** Hub Plain chats on API or local models run no process of their own, so they show no RAM (Ollama's shows under local models). A Strata service that broke away from its job isn't counted under Strata.

## Changes
Branch `feat/T-063-ram-usage`.
- Core: `src-tauri/src/ram/` (new: `probe.rs` Win32 reads, `mod.rs` registry, sampler and command, tests), `providers/process.rs` (`Job::pids`, job kept on `RunningTask`), `providers/mod.rs`, `chats/runs.rs`, `orchestrator/engine.rs`, `providers/strata_runtime.rs` (register runs), `system.rs`, `lib.rs`, `Cargo.toml` (`Win32_System_ProcessStatus`).
- UI: `src/ram/` (types, store, dev mock), `src/ui/StackedArea.tsx`, `src/usage/MemorySection.tsx`, `ActivityTrail.tsx`, `liveRuns.ts`, `ChatView.tsx`, `AgentPanel.tsx`, `JobsView.tsx`, `lib/format.ts` (`formatMb`).
- Docs: DESIGN.md "Memory", COMPONENTS.md "StackedArea" plus image.

## Verification
- `cargo test --lib`: new `ram::` tests (process split, loop guard, peaks, ended runs, one-hour history, event shape) pass; fmt and clippy clean for the changed code.
- The Windows-only code (`ram/probe.rs`, `Job::pids`) type-checks and passes clippy for `x86_64-pc-windows-msvc` against windows-sys 0.61.
- `npm run typecheck`, `lint`, `format:check` pass. Dev preview: Usage, chat and Jobs show the readings with no page errors. Screenshots in `shots/T-063/`.
- Not yet run on a real Windows PC.
