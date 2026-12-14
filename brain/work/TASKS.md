# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-106 Collapsible sections in the Extensions tab](tickets/in-progress/T-106-collapsible-extension-sections.md): fold each type section, remembered across restarts; a search always shows its matches
- [T-105 Stop the dev app without killing the release app](tickets/in-progress/T-105-dev-app-stop.md): `npm run dev:debug:stop` kills only the dev tree; no kills by image name
- [T-104 A dev app started from an agent chat carries that chat's session variables](tickets/in-progress/T-104-session-env-leak.md): the hub drops the parent session's variables from every CLI it spawns; owner to confirm the stuck "working" symptom is gone
- [T-103 Extensions tab redesign](tickets/in-progress/T-103-extensions-redesign.md): cards, type tabs with counts, logo chips, details drawer; writes still previewed and backed up
- [T-099 A blocked task no longer lets the job finish](tickets/in-progress/T-099-blocked-task-resume.md): a blocked job stays live, permission refusals are named, the owner can retry or dismiss
- [T-098 Waiting-for-you prompts for review and QA](tickets/in-progress/T-098-review-qa-prompts.md): a task in Review blocks the job with a Run / Skip prompt per step, amber badge, Needs you row, one toast per step; branch feat/T-097-blocked-task-resume

## Open

