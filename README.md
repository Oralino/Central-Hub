<div align="center">

<img src="brain/design/brand/logo/app-icon.svg" alt="Central logo" width="96" height="96">

# Central

**All your AI coding agents in one app. Swap models mid-chat.**

Claude, GPT, Gemini and local models, working as one team on your Windows PC.

[![Latest release](https://img.shields.io/github/v/release/Oralino/Central-Hub?style=flat-square&label=release&labelColor=111111&color=3B9EFF)](https://github.com/Oralino/Central-Hub/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/Oralino/Central-Hub/ci.yml?branch=main&style=flat-square&label=CI&labelColor=111111)](https://github.com/Oralino/Central-Hub/actions/workflows/ci.yml)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-3B9EFF?style=flat-square&labelColor=111111)](#get-started)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-3B9EFF?style=flat-square&labelColor=111111)](LICENSE)

### [Download for Windows](https://github.com/Oralino/Central-Hub/releases/latest)

[Features](#features) &nbsp;|&nbsp; [Phone](#on-your-phone) &nbsp;|&nbsp; [Get started](#get-started) &nbsp;|&nbsp; [Build from source](#build-from-source)

<br>

<img src="brain/design/readme/central-job.webp" alt="A finished build job in Central that passed review, QA and CI and was merged, with the same job open on a phone" width="100%">

</div>

<br>

Give Central a goal. A lead agent splits it into tasks, hands each one to the agent you chose for that kind of work, and has the result reviewed before it is merged. Every worker gets its own copy of the code, so agents never overwrite each other or your files.

The job above is real: Claude wrote the code, Codex reviewed it over three rounds, and it passed QA and CI before it became a [merged pull request](https://github.com/Oralino/Central-Hub/pull/105) in this repository.

## Why Central

- **Use what you already pay for.** Your Claude Code, Codex and Antigravity logins work as they are. API keys and local models are optional.
- **Never stuck on one model.** Out of quota, or want a second opinion? Swap models and keep the same chat.
- **Pick the right model for each job.** Let one model plan, another write, a third review, and a local one do the small stuff.
- **Stay in control.** You decide what agents may do without asking, reviews come before merges, and optional limits stop a job that runs too long or costs too much.
- **Leave your desk.** Follow the work and answer your agents from your phone.

## Features

### Swap models without starting over

Move a chat from Claude to Gemini, GPT or a local model at any point. Central hands the new model a short summary or the full history, so it carries on where the last one stopped. Below, Opus reaches its 5-hour limit and Gemini finishes the work in the same chat.

<img src="brain/design/readme/central-switch.webp" alt="Left: a chat where Opus reaches its limit and Gemini Neon continues. Right: the model menu, with Claude Code, Antigravity and Codex models, effort levels and how to carry the chat over" width="100%">

### Every chat in one place

Start or resume chats from Claude Code, Codex, Antigravity, an API or a local model, all in one sidebar. Changes, files, a terminal and a browser open right beside the conversation.

<img src="brain/design/readme/central-chat.webp" alt="A chat with an Antigravity agent that opened a pull request, with projects in the sidebar and the side panel showing its team and results" width="100%">

### Build a team

Choose who writes, who reviews and who leads, with a model and effort level for each. The same team helps in chats and runs build jobs.

<img src="brain/design/readme/central-roster.webp" alt="The Roster with four members on Gemini, Claude and a local model, each with a role and the quota it has left" width="100%">

### Know your limits before you hit them

See how much of each plan is used, when it resets, and whether you are on pace to run out. Tokens and API costs are tracked by provider, model and chat.

<img src="brain/design/readme/central-usage.webp" alt="Plan limits for Claude Code, Antigravity and Codex, with a warning that Codex is close to its limit" width="100%">

### And the rest

| | |
|---|---|
| **Build jobs** | A live task board, each worker in its own git worktree, then review, QA, pull request and merge |
| **Needs you** | One list of every approval, question and blocked task |
| **Shared rules** | Your `CLAUDE.md` and `AGENTS.md` reach every agent, whichever tool it runs on |
| **Extensions** | MCP servers, plugins, skills and agents of your tools in one place, with a preview and a backup before each change |
| **Central API** | One model that picks the best of your API providers that can answer, and moves on when one runs out or goes silent |
| **Local models** | Load and unload models, and see the memory they use |
| **Themes** | Dark, warm dark, charcoal and light, or your own with an image or video background, as in these pictures |

## On your phone

Central also runs on your phone as a home-screen app. Click **Phone** in the app, scan the QR code, and you have your chats, jobs, approvals and even the terminal with you.

<img src="brain/design/readme/central-phone.webp" alt="Central on a phone: the chat list, a finished build job and the team roster" width="100%">

- **Private:** the connection goes through your own [Tailscale](https://tailscale.com) network, which needs to be on the PC and the phone. Central has no server in between.
- **Safe:** risky steps such as merging, deleting or running a terminal ask for your fingerprint or face, unless you turn that off.
- **Off by default:** nothing is reachable until you turn it on, and you can remove a phone at any time.

Tested on Android. It is built for iPhone too, but hasn't been tried on one yet.

## Get started

1. Download `Central_<version>_x64-setup.exe` from the [latest release](https://github.com/Oralino/Central-Hub/releases/latest) and run it.
2. Open **Settings > Tools** to find or install the agents you want to use.
3. Pick a folder, choose a model and say what to build.

You need Windows 10 or 11 (64-bit) and at least one agent, API key or local model. The installer isn't code-signed yet, so Windows may warn you the first time: choose **More info**, then **Run anyway**. After that, Central updates itself, and checks the signature of every update.

**Status:** Beta (`v0.1.15`), in active development. See the [changelog](CHANGELOG.md) for what's new. <!-- x-release-please-version -->

### Works with

| Type | Providers |
|---|---|
| **Agents you log in to** | Claude Code, Codex, Antigravity |
| **APIs** | Anthropic, OpenAI, and 133 more providers through Central API, with your own keys |
| **Local models** | Ollama, Strata |

A build job can be led by Claude Code, Antigravity, or an API or local model. Codex can write and review in one, but not lead it, and the OpenAI API can't be a worker yet. API keys are kept in Windows Credential Manager, never in files or logs.

## Build from source

Central is built with [Tauri 2](https://tauri.app) (Rust), React, TypeScript and Tailwind CSS. You need Node 22, [rustup](https://rustup.rs) (it installs the right Rust version by itself) and the Visual Studio C++ Build Tools.

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # installer in src-tauri/target/release/bundle/nsis/
```

<details>
<summary><b>Checks</b></summary>

<br>

CI runs these on every pull request.

```
npm run format:check
npm run lint
npm run typecheck
npm test               # frontend tests
npm run build
```

From `src-tauri/`:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

</details>

<details>
<summary><b>Releases and auto-updates</b></summary>

<br>

Central checks GitHub Releases (`releases/latest/download/latest.json`) at startup and every 4 hours, downloads the new installer in the background, verifies its Ed25519 signature and asks to restart. You can change this in **Settings > General**.

Every merge to `main` with a `fix:` or `feat:` commit updates one open pull request, "chore: release X.Y.Z", with the next version number and the changelog. To publish:

1. Run the release checks on that pull request and wait for CI to pass.
2. Merge it. The `v` tag, the signed update and `latest.json` follow by themselves, and the GitHub Release is published once its files are uploaded. If the build doesn't start or fails, run `gh workflow run release.yml --ref vX.Y.Z`.

This is set up in `.github/workflows/release-please.yml` and `.github/release-please-config.json`. It needs **Settings > Actions > General > Allow GitHub Actions to create and approve pull requests**, and the `TAURI_SIGNING_PRIVATE_KEY` secret matching `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`.

</details>

How it works inside: [ARCHITECTURE.md](brain/engineering/ARCHITECTURE.md). What is planned: [TASKS.md](brain/work/TASKS.md).

## License

[GNU General Public License v3.0](LICENSE). Icons by [Tabler Icons](https://tabler.io/icons) (MIT).
