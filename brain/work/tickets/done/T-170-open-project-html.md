# T-170: Open the project's HTML files in the built-in browser

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-25 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
HTML mockups couldn't be opened in the built-in browser: a `file:` address or a drive path was refused, and a relative path (`brain/design/mockups/x.html`) was looked up as the website `brain`. The file preview runs no scripts and loads no files next to the page, so mockups showed unstyled. The owner and the chat's agent should both be able to open them.

## Decision
A read-only loopback server for the chat's folder (`src-tauri/src/browser/site.rs`); the browser itself still never loads `file:`. A `file:` address or drive path that points inside the folder is turned into the server's address; any other is refused.
- **Why not allow `file:`:** the agent drives the same browser, so a page that steers it could have it read any file on the PC. The server opens only files in the chat's folder, through the file viewer's own rules (no `..`, no links out, no `.env`, keys or `.git`), and refuses a chat that runs in the home folder.
- **Address:** each folder has its own random host, `http://<32 hex>.localhost:<port>/`. The name is the key, gives each project its own origin, and lets `/absolute` links work. The address bar shows the path in the project instead.
- **What a page may load:** its own folder, inline code, Google Fonts and the usual script CDNs. Requests and forms to other sites are blocked (`Content-Security-Policy`), and the host name is not sent as a referrer. Rejected: no limits, since a page from a cloned repository could send project files away. Known limits: a page can still navigate itself to another site, and pictures from other sites don't load.
- **Opening:** "Open in browser" on the HTML preview and in the code editor's header, a path in the address bar, or `browser_navigate` with a path. Only `.html`, `.htm` and `.svg` (SVGs have no button: they already have the image view). An agent's page still opens quietly (T-151).
- **Not done:** reloading by itself when the file changes; Reload shows the current file.

## Changes
Branch `feat/T-170-open-project-html`. New `browser/site.rs`; `browser/mod.rs` (`open_address`), `chats/mod.rs` (`browser_folder`), `artifacts/preview.rs` and `files/mod.rs` (shared helpers); `BrowserArtifact.tsx`, `BrowserStart.tsx`, `ArtifactPanel.tsx`, `store.ts`, `api.ts`, `browserEvents.ts`, `ChatArtifacts.tsx`, `media.tsx`, `App.tsx`.

PR https://github.com/Oralino/Central-Hub/pull/160. Commits:
- `43c1d99` feat: open the project's HTML files in the built-in browser (T-170)

## Verification
- **Dev app over the debug port, 2026-12-25** (dark theme): opened `jobs-redesign.html` from the code editor's button, a page from the HTML preview's button, and pages by relative path, drive path and `file:` address; styles, scripts, fonts and logos loaded, a button in the page worked, Reload showed an edited file, and asking for the same file again reused its tab. A missing file, `C:\Windows\win.ini` and `../x.html` were refused with a reason; `example.com` still opened.
- **From inside a project page:** `/.env`, its encoded and `::$DATA` forms, `/.git/config`, `/../`, `/CON` and `/nul` gave 404; requests to another site and to the app's address were blocked; Central's commands were refused.
- **Agent:** a Haiku chat (Low) in a scratch folder opened a page by path and got the two refusals; its browser opened quietly under its own chat. Chat archived, folder removed.
- **Not tested:** light theme (no colours changed), a narrow window, Antigravity and Codex agents, a release build.
- **Checks:** clippy with warnings as errors, `cargo fmt --check`, Prettier, ESLint, typecheck and build pass. `cargo test`: last full run 1128 passed, 0 failed; the two full runs before it each had one failure, a job review test that also fails on unchanged `main` under load ([T-171](T-171-late-job-status.md)).
- **Review:** GPT-6-Luna (Codex), 3 findings, no code change: `file:` input inside the folder is meant to work (wording above made clearer); a slow local client can hold connections for 30 s, as with the other loopback server; SVGs have no button on purpose. QA searches on the changed files clean.

Screenshots: [preview button](T-170-img/preview-button.png), [editor button](T-170-img/editor-button.png), [mockup in the browser](T-170-img/mockup-in-browser.png).
