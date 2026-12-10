# Central Hub

A lightweight Windows desktop app for running a team of AI coding agents. You set up an orchestrator (for example Claude Opus) that plans a build, hands tasks to worker agents on other providers, reviews their work and merges it into a branch for you to review.

Supported providers (planned): Claude Code CLI, Anthropic API, OpenAI / Codex, Ollama, Strata, Antigravity.

**Status:** in planning; no code yet.

## Planned features
- Agent roster editor: choose how many agents, their provider, model, effort and role; save presets.
- Build jobs: give a goal and a project folder; each worker gets its own git worktree.
- Live progress: per-agent status, logs and the task board.
- Token and cost tracking per agent and per job.

## Stack
Tauri 2 (Rust) with a React + TypeScript + Tailwind CSS UI. Windows only.

## Setup and build
TBD once the project is scaffolded.
