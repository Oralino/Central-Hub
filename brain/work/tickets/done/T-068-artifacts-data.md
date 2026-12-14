# T-068: Data artifacts: JSON/YAML, SQLite, spreadsheets and Mermaid diagrams (phase 3a)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Phase 3 of the artifacts panel (T-064, T-066) covers documents and data. This ticket is the data half: agents often produce or change config files, API specs, databases, spreadsheets and diagrams, and the panel only showed them as text (or not at all for binary files). Mockups 9 (spreadsheet), 12 (diagram), 13 (JSON) and 14 (SQLite) were approved on 2026-12-12. Documents, PDF and slides follow in their own ticket.

## Decision
- **Opening files:** the file tree, the chat's edit card and double-click pick the artifact by extension (`fileKind`): `.json`/`.yaml` → data tree, `.db`/`.sqlite` → SQLite, `.csv`/`.tsv`/`.xlsx`/`.xlsm` → spreadsheet, `.mmd`/`.mermaid` → diagram, everything else → code. "Open as text" keeps the code editor one click away.
- **JSON/YAML:** collapsible tree with a `$.path` bar, filter (matches and their parents), Raw and Table (arrays of objects) views, a side column with validation (parse errors with line and column; light OpenAPI checks such as responses without a description) and the selected value (type, keys, size, copy path or value). Values changed since the previous version are tinted. YAML's parser (`yaml`, ISC) loads only for YAML files.
- **SQLite:** read in the core with rusqlite. The file opens read-only (`SQLITE_OPEN_READ_ONLY`, `query_only`, ATTACH limit 0, extensions off); statements that would write are refused before they run (`sqlite3_stmt_readonly`); each query stops after 10 s and returns at most 1,000 rows. `SQLITE_LIMIT_LENGTH` is 4 MB, so `zeroblob`, `group_concat` or `printf` can't build a gigabyte value, and text cells are clipped as bytes before they are converted. Tables and views with row counts (3 s budget for counting) and columns with PK/FK, a SQL editor (Ctrl+Enter), results with CSV export. Rejected: letting the owner write to the database from the panel; a data-loss risk for little gain.
- **Spreadsheets:** `.xlsx`/`.xlsm` read in the core with calamine (MIT; values, dates as ISO text, formulas; 5,000 rows × 200 columns per sheet, 64 MB files), so no spreadsheet library ships in the UI. Cells are streamed one by one (`worksheet_cells_reader`) and only those inside the caps are kept: calamine's `worksheet_range` allocates every cell between A1 and the last one (it stops at 100 million, still gigabytes), so a sheet with one cell at XFD1048576 would exhaust memory. A workbook whose zip declares more than 256 MB uncompressed for one part or 512 MB in all is refused, and at most 2 million cells are looked at per sheet. `.xls` and `.ods` were dropped: calamine only reads them into a dense range, which can't be bounded first; they open in Excel. Release builds use `panic = "abort"`, so `catch_unwind` couldn't stop a parser panic; inputs are bounded before parsing instead. `.csv`/`.tsv` parsed in the UI (RFC 4180, separator guessed). Grid with column letters, formula bar, selection with Sum/Avg/Count, sort, filter, sheet tabs, a bar chart of the selected column, and cells changed since the previous version tinted. CSV cells can be edited and saved (Ctrl+S, refused when the file changed on disk). Cells keep their text as written (`007`, `1,234`, `1.50`, long ids): numbers are derived only to sort, sum and chart, the grid and formula bar show the original text, and saving rewrites only the edited records, so quoting and line endings elsewhere stay byte for byte; workbooks are read-only and open in Excel from the header. Rejected: writing .xlsx, which would drop formatting the owner's file may have.
- **Mermaid:** source next to the diagram (or either alone), re-rendered as you type, Ctrl+S saves, lines changed since the previous version tinted, zoom and fit, SVG export. Mermaid (MIT, about 1.3 MB of chunks) loads only when a diagram opens, renders with `securityLevel: "strict"` and takes its colours from the current theme's tokens.
- **RAM:** every body is its own lazy chunk; Mermaid and YAML are further lazy imports. The main bundle grows by about 2 KB.
- Four icons: braces, database, table, diagram. No new kit components.

## Changes
Branch `feat/T-068-artifacts-data`, on top of `feat/T-066-artifacts-web`.
- Core: `src-tauri/src/artifacts/data.rs`, `data_tests.rs`; commands `artifact_sqlite_schema`, `artifact_sqlite_query`, `artifact_read_workbook` in `lib.rs`; dependencies `calamine`, rusqlite `limits` feature, dev dependency `rust_xlsxwriter` for test fixtures.
- UI: `src/artifacts/DataArtifact.tsx`, `SqliteArtifact.tsx`, `SheetArtifact.tsx`, `DiagramArtifact.tsx`, `csv.ts`; `fileKind`/`openFile` in `store.ts`; the changed-lines highlight moved to `codemirror.ts` to share it; dependencies `yaml`, `mermaid`.
- Docs: ARCHITECTURE.md (Artifacts), DESIGN.md (Artifacts panel), icons.

## Verification
- `cargo test --lib artifacts::data_tests`: 6 tests (schema with views, counts and keys; typed cells and blobs; writes, ATTACH and `query_only` refused and the file unchanged; 1,000-row cap and the timeout; a non-SQLite file; a generated .xlsx with dates, formulas and a sheet that starts at D3), plus `SQLITE_LIMIT_LENGTH` refusing `zeroblob(1e9)` and a huge `printf`, long text clipped before conversion, and a cell at XFD1048576 that leaves the sheet small.
- Typecheck, lint, format check, frontend build (Mermaid and YAML in their own chunks).
- CSV parse/splice checked with `007`, `"1,234"`, `1.50`, a 20-digit id, CRLF files and a last line of `""`: only the edited record changes.
- UI checked in the browser dev build with sample files: JSON with an OpenAPI warning, YAML, SQLite tables and a GROUP BY query, an .xlsx with a chart and a selection sum, a CSV, a Mermaid flowchart.
- Not yet run on Windows with real files.
