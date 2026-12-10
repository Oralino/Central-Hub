# Project Setup

Use this file once to initialize or retrofit a project with Claude Code.

Do not begin production coding until setup is complete. When setup is done, this file is archived or deleted (see section 8).

## Core Principle

Keep the project simple. The documentation and agent system should improve Claude's decisions and context efficiency, not create bureaucracy.

Avoid: premature abstraction, unnecessary dependencies, excessive agents or docs, enterprise architecture for small projects, unrequested features, unnecessary rewrites, agents with overlapping responsibilities.

Prefer: clear responsibilities, explicit requirements, incremental development, simple solutions first, docs that match the actual code.

## 1. Understand the Project

If this is an existing repo, inspect it first. Do not ask anything the codebase already answers.

Ask focused questions in small groups, **at most 2–3 rounds**. After that, propose a setup and mark remaining unknowns as `TBD`. Cover:

- goal and target users
- MVP features, future features, out-of-scope items
- platform and preferred tech stack
- UI/UX needs
- architecture and integrations
- storage, auth, security
- testing and deployment expectations
- constraints: budget, deadline, hosting, team size
- git workflow (branching, commit conventions)

If I'm unsure about a technical choice, recommend the simplest option and briefly explain the tradeoffs. Do not add technologies or dependencies without a clear need.

## 2. Determine Documentation

Project knowledge lives in a `brain/` folder with one subfolder per question. Only `CLAUDE.md` and `README.md` stay in the root, where Claude Code and GitHub look for them.

```
CLAUDE.md                       # rules, commands, workflow, agent rules, doc ownership table
README.md                       # setup, usage, build
brain/
├─ product/      what it does and says
│  ├─ REQUIREMENTS.md           # goal, features, owner decisions, scope, acceptance criteria
│  └─ CONTENT.md                # all UI copy (only if the project has meaningful UI text)
├─ design/       how it looks
│  └─ DESIGN.md                 # UI/UX and visual rules (design-advisor maintains, owner approves)
├─ engineering/  how it works
│  └─ ARCHITECTURE.md           # components, data flow, state, APIs, storage, decisions, known limits
└─ work/         what's being done
   ├─ TASKS.md                  # current, next, done, bugs
   └─ HANDOFF.md                # session handoff, only when written; local, never committed
```

- Create only the files that are useful for this project. Omit a subfolder that would be empty (e.g. no `design/` for a CLI or library).
- Project-specific docs (e.g. `API.md`, `SECURITY.md`, `DATA.md`, an integration doc) go in the matching subfolder, only when justified.
- `CLAUDE.md` must list every doc in a table: what it owns and who maintains it.
- Add `brain/work/HANDOFF.md` to `.gitignore`.

Rules: no filler docs, no duplicated information, one clear responsibility per file, prefer references between files over repetition, keep everything concise enough to use as context.

## 3. The Engineering Team (global)

The team and its rules are global, not per project: `~/.claude/CLAUDE.md` ("Engineering team") and the agents in `~/.claude/agents/` (`junior-engineer` Haiku, `engineer` Sonnet, `senior-engineer` Opus, `code-reviewer` Sonnet, `qa-checker` Haiku, `design-advisor` Opus). They cover triage by difficulty, "Opus thinks, Sonnet builds", vague requests, escalation, briefs, review and QA by tier, agent effort, and context efficiency. Do not copy those rules into the project.

Setup decides only what this project adds:

- **Always-hard areas:** code that gets Opus diagnosis and design plus reviewer and QA whatever the change size (e.g. auth/security, storage, payments, build system, external APIs, extension permissions). Name the parts that must also be written by Opus, if any.
- **Design:** whether `design-advisor` applies (only projects with a visual UI) and where `DESIGN.md` lives.
- **Release checks:** what Reviewer and QA must run at milestones and releases besides lint, tests and build (e.g. a privacy scan, a packaged-app smoke test).
- **Project-only agents:** usually none. Add one only for a job the global team does not cover (e.g. a domain-specific checker), with no overlap and never under a global agent's name: a project agent with the same name replaces the global one.

Effort: I set the main session's effort myself. Before a task, Claude states its tier, who does it and the recommended effort in one line, so I can switch; it recommends a switch only at task boundaries. Agents get their effort from the triage table.

## 4. Git Workflow

Agree these during setup; they go in the project's `CLAUDE.md`.

- Commit after each completed task, once its review and QA have passed, not before. Only the main session commits.
- Follow the commit convention agreed during setup (e.g. Conventional Commits), one logical change per commit.
- Never commit secrets or credentials.
- Never push or force-push without asking me first.
- If the working tree has unrelated changes, ask before committing.

## 5. Existing Repositories

- Inspect before proposing changes.
- Preserve working code; never recreate or re-initialize the project.
- Don't reorganize folders or refactor just to match new docs.
- Preserve useful content from existing `.md` files.
- Update docs to match the actual implementation.
- Flag contradictions between docs and code instead of guessing.

## 6. Propose Before Building

Before creating or changing anything, show me:

1. Recommended `.md` files and why each is needed
2. Existing files to keep as-is, to update, or to remove as unnecessary
3. What the project adds to the global team: always-hard areas, design-advisor yes/no, release checks, and any project-only agent (model, responsibility, why the global team does not cover it)
4. High-level directory structure
5. Unresolved decisions

Keep the setup as small as practical. Do not start feature development.

## 7. Create the Setup

Once direction is clear, create or update the setup from my answers, the existing repo, and verified project files.

- Do not invent requirements, features, metrics, or integrations.
- Mark unresolved decisions as `TBD`.
- Keep docs concise and non-duplicative.

Create a project-only agent (rare, see section 3) in the project's `.claude/agents/`, as a markdown file with frontmatter:

```
---
name: <short-kebab-name, not a global agent's name>
description: <when Claude should delegate to this agent; this drives automatic delegation>
tools: <minimal tool list; read-only (no Edit/Write) for review and QA agents>
model: <opus | sonnet | haiku>
---
```

The body must state: responsibility, when to use it, which files and context to inspect, whether it may modify production code, and what it reports back. Review and QA agents report only: enforce that with tool access, not just instructions.

## 8. After Setup

1. **Write only the project's own rules into `CLAUDE.md`**: the additions from section 3, the git workflow from section 4, and the build, test, lint, and run commands. Add one fallback line to its Agents section: the team is defined in `~/.claude/` and, without those agents, the main session does the work itself. Do not copy the global team rules.
2. **Delete this file or move it to `brain/archive/`** so it isn't loaded as context in later sessions.
3. Show the final file tree.
4. Summarize key decisions and list remaining `TBD` items.
5. Flag contradictions, missing information, and duplication.
6. Confirm the always-hard areas and any project-only agent's responsibility and model.
7. Recommend the next development step.

Do not begin major production implementation until I say to proceed.
