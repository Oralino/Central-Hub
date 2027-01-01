# T-227: HTML mockups open hidden on "Loading the page…" and require an extra click

- **Type:** bug
- **Status:** done
- **Opened:** 2027-01-01 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Opening an HTML mockup in the built-in browser often got stuck on a blank "Loading the page…" screen until the window or panel was resized. Clicking an HTML file in a chat reply also opened the scriptless, unstyled file preview instead of the built-in browser, forcing an extra "Open in browser" click every time.

## Cause
- **Hidden webview race:** clicking "Open in browser" from `Files` (the HTML preview or code editor) mounted `BrowserArtifact` for one render with `active={false}` before `useChatPanel` switched the side panel to `Browser`. `BrowserArtifact` immediately called `browser_open(..., visible: false)`. A tick later, `active` became `true` and `BrowserArtifact` called `browser_bounds(..., visible: true)` while `browser_open` was still creating the WebView2. Because `browser_bounds` did not wait on `gate()`, it either returned early before the webview existed or showed the webview right before `create_page` called `wv.hide()` for `visible == false`. `BrowserArtifact` never re-synced after `browserOpen` resolved, leaving the child WebView2 invisible (`IsWindowVisible = false`).
- **Missed initial load state:** `onBrowserState` subscribed asynchronously while `browser_open` ran; if `on_page_load` finished first, `page.loading` stayed `true` and `page.url` stayed the raw relative path (breaking "Open in your default browser").
- **Reused hidden webview:** `browser_open` did not call `wv.hide()` when reusing an existing webview with `visible == false`.
- **Paths with query, hash or quotes:** `site::local_path` did not strip wrapping quotes/backticks or `?query`/`#hash` after the extension, so paths like `chat-color-proposal-v2.html?themes` or `"C:\...\mockup.html"` were treated as web hosts or searches, and `shownAddress` dropped `?query`/`#hash`.
- **Extra click for HTML in replies:** `src/files/open.ts` sent `.html`/`.htm` files to `FileArtifact` (`HtmlViewer`, sandboxed without scripts or local stylesheets) instead of `openPageInBrowser`.

## Decision
- **Serialize `browser_bounds` with `gate()`** in `src-tauri/src/browser/mod.rs`, call `wv.hide()` when reusing an existing webview with `visible == false`, and return the page's `StateEvent` from `browser_open` so `BrowserArtifact` has the real URL, title and loading state even if `on_page_load` beat the event listener.
- **Re-sync after `browserOpen` resolves** in `src/artifacts/BrowserArtifact.tsx` (without clobbering any live `browser://state` event that already arrived), and clear stale `failed` state on retry.
- **Accept wrapped paths and `?query`/`#hash`** in `src-tauri/src/browser/site.rs` without splitting `#` inside file names such as `my mockups/a#1.html` (split only after `.html`/`.htm`/`.svg`), and preserve `?query`/`#hash` in `shownAddress`.
- **Open HTML files from chat replies directly in the built-in browser** (owner decision, 2027-01-01): `src/files/open.ts` calls `openPageInBrowser` for `.html`/`.htm` when no line number is given (a path with `:line` still opens the code editor at that line). `PathChip` offers **Open in browser** and **Edit source** for HTML files; the `Files` tree still opens `.html` in the code editor. Project-page browser tabs show the file's basename instead of generic "Browser".
- **Phone (T-187):** no new Tauri command; `src/phone/toolsChoice.ts` already routes `{ kind: "browser", url }` to `BrowserScreen` via `ask`, so tapping an HTML file in a reply on the phone opens it there too (still gated by the existing page confirmation rule).

## Changes
Branch `fix/T-227-browser-html-open`, [PR #192](https://github.com/Oralino/Central-Hub/pull/192), merged 2027-01-01 as `805ceea`. Commit `72f2b3a` fix: open HTML mockups directly and visibly in built-in browser (T-227).
- `src-tauri/src/browser/mod.rs`: `browser_bounds` acquires `gate()`, `browser_open` hides reused webviews when `!visible` and returns `StateEvent` (`pub struct StateEvent`, `BrowserState::state_of`).
- `src-tauri/src/browser/site.rs`: `trim_wrapping` and `split_page_suffix` so `local_path` and `page_url` handle wrapped quotes/backticks and `?query`/`#fragment` after `.html`/`.htm`/`.svg` without splitting `#` inside file names, plus unit tests.
- `src/artifacts/BrowserArtifact.tsx`, `api.ts`, `devMock.ts`: re-sync bounds/visibility when `browserOpen` resolves, apply returned `BrowserState` when no live `browser://state` arrived yet, run lifecycle effect before `sync`, clear `failed` on retry, and keep `?query`/`#hash` in `shownAddress`.
- `src/artifacts/store.ts`, `tests/artifacts/store.test.ts`: project-page browser tabs use the file's basename (`artifactTitle`), tab-title numbering deduplicates within the same `spec.kind`, plus unit tests.
- `src/files/open.ts`, `src/files/PathChip.tsx`: HTML files without a line number open directly in the built-in browser (`openPageInBrowser`); `openFileSource` and PathChip's **Edit source** item keep code editing one click away.

Screenshot: [menu and rendered mockup in browser](../img/T-227-browser-and-menu.png).

## Verification
- **Dev app (`npm run dev:debug`, 125% dark custom theme):**
  - Opened `PathChip` menu on `brain/design/mockups/chat-color-proposal-v2.html`: showed **Open in browser**, **Edit source**, **Show in folder**, **Copy path**; `cdp.mjs align "[role=menu]"` reported `0 off, 1 check` (focused item ring).
  - Clicked **Open in browser** directly from `PathChip`: opened tab `chat-color-proposal-v2.html` with child `WRY_WEBVIEW` `IsWindowVisible = True` immediately (no resize needed), Reload button shown (not stuck loading), and `cdp.mjs align "[data-area=side]"` reported `0 off, 0 check`.
  - Clicked **Edit source** (opened `CodeArtifact` in `Files`), then clicked the header globe **Open in browser** button: opened tab `chat-color-proposal-v2.html` (without a duplicate ` 2`) with `IsWindowVisible = True` immediately.
  - Typed real input in the Browser address bar: `brain/design/mockups/chat-color-proposal-v2.html?themes` loaded with `location.search === "?themes"` and `bodyClass === "only-themes"` (3 theme columns rendered); backtick-wrapped `` `brain/design/mockups/chat-color-proposal-v2.html#top` `` loaded with `location.hash === "#top"` and preserved `#top` in the address bar; missing file `brain/design/mockups/nope-does-not-exist.html` showed a plain error toast.
  - Switched `Chat` -> `Usage` -> `Chat`: child `WRY_WEBVIEW` hid (`vis = False`) on `Usage` and returned (`vis = True`) on `Chat`.
  - Visual check: opened `T-227-browser-and-menu.png` (cropped PathChip menu and Browser panel with `?themes` rendered).
- **Checks:** `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm test` (311 passed), `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (1,294 passed, 0 failed; 23/23 `browser::` tests).
- **Review and QA (`codex-qa-2`, Gemini Hydrogen, `hub-f8bbf1597189`):** opened `T-227-browser-and-menu.png`, no findings in the scoped diff, QA searches passed (`git ls-files ".env*"` also confirmed empty by lead).
- **Not tested in dev app:** light theme, narrow window (`<1200px` overlay panel), phone app, clicking a `FileCard` directly, HTML path with `:line`, double-quoted Windows path typed live in the address bar (unit-tested in `site.rs`), live home-folder refusal, and **Open in your default browser** button.
