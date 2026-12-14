# T-069: Document artifacts: Markdown and Word, PDF and PowerPoint (phase 3b)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The documents half of artifacts phase 3 (data was T-068). Agents write and change READMEs, guides, contracts and decks, and the panel showed them as plain text or not at all. Mockups 8 (document), 10 (PDF) and 12 (slides) were approved on 2026-12-12.

## Decision
- **Opening files:** `fileKind` maps `.md`/`.markdown`/`.docx` → document, `.pdf` → PDF, `.pptx` → slides.
- **Document:** an outline of headings (click to jump), the page in the document typography, word count and reading time. When the agent changes a Markdown file, each changed paragraph shows inline (inserted words tinted, removed words struck) and as a card in a Suggestions column: Accept marks it reviewed; Reject writes the earlier paragraph back to the file (refused if the file changed on disk) and leaves the other suggestions open. Suggestions compare with the text before the agent's latest edit; a save from Edit mode counts as reviewing them all. Edit mode is a Markdown editor with Heading, Bold, Italic, Link, List and Table buttons and Ctrl+S. A comment box sends a note (with the selected text quoted) to the chat's message box. Export: .md, .html, or Print / Save as PDF. Version picker like the other artifacts.
- **Word:** converted in the UI with mammoth (BSD-2) and sanitised with DOMPurify to text structure only (no images, scripts, styles or links' targets). Read-only: Reject is disabled and the header opens the file in Word. Changes between versions still show, from the raw text. Rejected: writing .docx, which would drop the owner's formatting.
- **PDF:** pdf.js (Apache-2.0) with its worker bundled; no scripts or XFA. Thumbnails, continuous pages, fit width, fit page or a percentage, Find (Enter for next) with hits highlighted in the selectable text layer, page pill. Pages draw only when near the view and give their canvas back when far, so a long PDF doesn't hold every page in RAM. Only the first page is measured before the PDF shows; the rest are measured afterwards in batches of 25 (up to 1,000 pages; later ones keep the first page's size).
- **Slides:** read in the core (zip + quick-xml) into text boxes, pictures and tables with their EMU frames; placeholder positions inherited from the layout and master; theme colours and backgrounds; notes; hidden slides. The UI lays them out to scale, with thumbnails, speaker notes and Present (full screen, arrows, Esc). Charts and SmartArt show as labelled boxes; the full fidelity is one click away in PowerPoint. Pictures are blob URLs freed on close (none is made after close). Limits against hostile decks: XML nesting stops at 100 levels (the tree walk and its drop are recursive, so deeper nesting would overflow the stack and abort the app), 400,000 elements per part, 128 MB of XML per deck, and part reads are capped by bytes actually read, not the size the zip claims. Skipped slides leave no gap in the numbering. Rejected: rendering .pptx in a JS library, which ships megabytes and still loses fidelity.
- **RAM:** each body is its own chunk; pdf.js, mammoth and DOMPurify load only when such a file opens.
- Two icons: document, slides. No new kit components; `.doc-html`, `.pdf-text` and `.artifact-paper` styles in `styles.css`.

## Changes
Branch `feat/T-069-artifacts-documents`, on top of `feat/T-068-artifacts-data`.
- Core: `src-tauri/src/artifacts/slides.rs`, `slides_tests.rs`; commands `artifact_read_deck`, `artifact_pptx_media`, `artifact_read_bytes`; dependencies `zip` (deflate only), `quick-xml`.
- UI: `DocumentArtifact.tsx`, `PdfArtifact.tsx`, `SlidesArtifact.tsx`, `docDiff.ts`, dev samples in `devMockDocs.ts`; dependencies `pdfjs-dist`, `mammoth`, `dompurify`.
- Docs: ARCHITECTURE.md, DESIGN.md, icons.

## Verification
- `cargo test --lib artifacts::`: 47 pass, including 4 deck tests (layout inheritance, theme colours and notes, pictures from `ppt/media/` only, hidden slides and the slide limit), plus one for deep and huge XML being refused.
- `docDiff` checked with a script: exact round trip, one suggestion per changed paragraph, a new heading and its text as one section, rejecting one suggestion keeps the others.
- Typecheck, lint, format check, frontend build.
- UI checked in the browser dev build: a Markdown guide with an agent edit (accept, reject, edit), a Word contract, a 3-page PDF with Find, a 5-slide deck with a picture, a table, a chart box and a hidden slide.
- Not yet run on Windows with real files.
