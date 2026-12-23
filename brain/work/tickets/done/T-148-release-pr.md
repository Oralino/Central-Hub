# T-148: Prepare releases in an automatic pull request

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
A release needed a hand-made version bump in five files, a pull request and a tag. The owner wants the version to follow `main` by itself.

## Decision (owner, 2026-12-22)
- `release-please` keeps one pull request open with the next version and `CHANGELOG.md`, updated on every push to `main`. Merging it releases.
- **Rejected:** a release on every merge. Each small merge would send an update to every user, with no time for the release checks.
- Before 1.0, features and fixes raise the last number (0.1.6 to 0.1.7) and breaking changes the middle one.
- **No extra token.** GitHub starts no workflow for a tag or pull request made with `GITHUB_TOKEN`, except through `workflow_dispatch`, so `release-please.yml` starts CI and the release build that way.
- The release stays a draft until the installer and `latest.json` are uploaded, so installed copies never look for files that aren't there yet. The tag is made at once (`force-tag-creation`), or release-please loses track of the last release.

## Changes
`.github/workflows/release-please.yml`, `.github/release-please-config.json`, `.github/release-please-manifest.json` (new), `.github/workflows/release.yml`, `ci.yml`, `README.md`, `CLAUDE.md`. Branch `ci/T-148-release-pr`, PR https://github.com/Oralino/Central-Hub/pull/140

Needs the repository setting "Allow GitHub Actions to create and approve pull requests" (turned on 2026-12-22). Merge only after v0.1.6 is published, because the manifest starts from it.

## Verification
- release-please's own updaters, run locally on the seven version files: each changes only the version. `tauri.conf.json` also gets one array spread over three lines, once.
- The workflow files parse.

Ran on GitHub since: it opened the release pull requests 142 and 144, and v0.1.8 was published from the second.

Review: Sonnet Reviewer through Central, three findings, all fixed and rechecked: the release build runs only on a `v*` tag and refuses a published version, an older version can't become the latest, and a failed CI start can't skip the release build.
The PowerShell checks were run against the real v0.1.5 release, read-only.

## Closed
Merged in [PR 140](https://github.com/Oralino/Central-Hub/pull/140). Commits:
- `69a45bf` ci: prepare releases in an automatic pull request (T-148)
- `239461e` feat: keep finished subagents and tasks with their reply (T-148)
