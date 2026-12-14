//! Tests for the data artifacts (T-068): SQLite read-only access and spreadsheet reading.

use std::time::Duration;

use rusqlite::Connection;
use serde_json::json;

use super::data::*;

fn sample_db(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("invoices.db");
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE clients (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
         CREATE TABLE invoices (id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES clients(id),
                                total REAL, status TEXT, note BLOB);
         CREATE VIEW open_invoices AS SELECT * FROM invoices WHERE status <> 'paid';
         INSERT INTO clients VALUES (1, 'Globex'), (2, 'Hooli');
         INSERT INTO invoices VALUES (1, 1, 1180.5, 'sent', x'0102'), (2, 2, 3075.25, 'paid', NULL),
                                     (3, 1, 860, 'draft', NULL);",
    )
    .unwrap();
    path
}

#[test]
fn schema_lists_tables_views_counts_and_keys() {
    let dir = tempfile::tempdir().unwrap();
    let s = sqlite_schema(&sample_db(dir.path())).unwrap();
    assert!(!s.sqlite_version.is_empty());
    let names: Vec<_> = s
        .tables
        .iter()
        .map(|t| (t.name.as_str(), t.kind.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("clients", "table"),
            ("invoices", "table"),
            ("open_invoices", "view")
        ]
    );
    let inv = &s.tables[1];
    assert_eq!(inv.rows, Some(3));
    let client_id = inv.columns.iter().find(|c| c.name == "client_id").unwrap();
    assert_eq!(client_id.references.as_deref(), Some("clients.id"));
    assert!(inv.columns[0].pk);
    assert_eq!(inv.columns[2].decl_type, "REAL");
    assert!(s.tables[0].columns[1].not_null);
}

#[test]
fn queries_return_typed_cells() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample_db(dir.path());
    let r = sqlite_query(
        &db,
        "SELECT c.name, count(*) AS open, sum(i.total) AS owed, i.note FROM invoices i \
         JOIN clients c ON c.id = i.client_id GROUP BY c.name ORDER BY owed DESC;",
    )
    .unwrap();
    assert_eq!(r.columns, ["name", "open", "owed", "note"]);
    assert_eq!(r.rows[0][0], json!("Hooli"));
    assert_eq!(r.rows[1][1], json!(2));
    assert_eq!(r.rows[1][2], json!(2040.5));
    assert!(!r.truncated);
    let blob = sqlite_query(&db, "SELECT note FROM invoices WHERE id = 1").unwrap();
    assert_eq!(blob.rows[0][0], json!("<blob 2 bytes>"));
}

#[test]
fn nothing_can_change_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample_db(dir.path());
    for sql in [
        "DELETE FROM invoices",
        "UPDATE clients SET name = 'x'",
        "DROP TABLE clients",
        "CREATE TABLE t (a)",
        "PRAGMA query_only = OFF",
    ] {
        let _ = sqlite_query(&db, sql);
    }
    let other = dir.path().join("other.db");
    let attach = sqlite_query(&db, &format!("ATTACH '{}' AS o", other.display()));
    assert!(attach.is_err());
    assert!(!other.exists());
    let writes = [
        "DELETE FROM invoices",
        "INSERT INTO clients VALUES (3, 'x')",
    ];
    for sql in writes {
        let e = sqlite_query(&db, sql).unwrap_err();
        assert!(e.contains("read-only"), "{sql}: {e}");
    }
    let c = Connection::open(&db).unwrap();
    let n: i64 = c
        .query_row("SELECT count(*) FROM invoices", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 3);
}

#[test]
fn big_results_are_cut_and_slow_queries_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample_db(dir.path());
    let r = sqlite_query(
        &db,
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n LIMIT 5000) SELECT x FROM n",
    )
    .unwrap();
    assert_eq!(r.rows.len(), MAX_QUERY_ROWS);
    assert!(r.truncated);
    let e = sqlite_query_within(
        &db,
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) SELECT count(*) FROM n",
        Duration::from_millis(200),
    )
    .unwrap_err();
    assert!(e.contains("was stopped"), "{e}");
}

#[test]
fn a_file_that_is_not_sqlite_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("notes.db");
    std::fs::write(
        &p,
        "just text, not a database at all, long enough to have a header",
    )
    .unwrap();
    assert!(sqlite_schema(&p).unwrap_err().contains("SQLite"));
}

#[test]
fn workbooks_give_values_dates_and_formulas() {
    use rust_xlsxwriter::{ExcelDateTime, Format, Formula, Workbook as Xlsx};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("q4.xlsx");
    let mut wb = Xlsx::new();
    let ws = wb.add_worksheet();
    ws.set_name("Invoices").unwrap();
    ws.write(0, 0, "Invoice").unwrap();
    ws.write(0, 1, "Amount").unwrap();
    ws.write(0, 2, "Due").unwrap();
    ws.write(1, 0, "INV-1042").unwrap();
    ws.write(1, 1, 4200).unwrap();
    let date = ExcelDateTime::from_ymd(2026, 11, 1).unwrap();
    ws.write_datetime_with_format(1, 2, &date, &Format::new().set_num_format("yyyy-mm-dd"))
        .unwrap();
    ws.write(2, 0, "INV-1043").unwrap();
    ws.write(2, 1, 1180.5).unwrap();
    ws.write_formula(3, 1, Formula::new("=SUM(B2:B3)").set_result("5380.5"))
        .unwrap();
    let s2 = wb.add_worksheet();
    s2.set_name("Summary").unwrap();
    s2.write(2, 3, true).unwrap();
    wb.save(&path).unwrap();

    let book = read_workbook(&path).unwrap();
    assert_eq!(book.sheets.len(), 2);
    let inv = &book.sheets[0];
    assert_eq!(inv.name, "Invoices");
    assert_eq!(
        inv.rows[0],
        [json!("Invoice"), json!("Amount"), json!("Due")]
    );
    assert_eq!(inv.rows[1][1].as_f64(), Some(4200.0));
    assert_eq!(inv.rows[1][2], json!("2026-11-01"));
    assert_eq!(inv.rows[3][1].as_f64(), Some(5380.5));
    assert_eq!(inv.formulas, [(3, 1, "=SUM(B2:B3)".to_string())]);
    // A sheet whose data starts at D3 keeps its position.
    assert_eq!(book.sheets[1].rows[2][3], json!(true));
    assert_eq!(book.sheets[1].rows.len(), 3);
}

#[test]
fn sqlite_cells_are_capped_before_they_are_built_or_copied() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample_db(dir.path());
    // SQLITE_LIMIT_LENGTH: a gigabyte value fails instead of being allocated.
    for sql in [
        "SELECT zeroblob(1000000000)",
        "SELECT printf('%.*c', 100000000, 'x')",
    ] {
        let err = sqlite_query(&db, sql).unwrap_err();
        assert!(err.to_lowercase().contains("too big"), "{sql}: {err}");
    }
    // A long text cell under the limit comes back clipped, with an ellipsis.
    let out = sqlite_query(&db, "SELECT printf('%.*c', 1500000, 'é')").unwrap();
    let text = out.rows[0][0].as_str().unwrap();
    assert_eq!(text.chars().count(), 2001);
    assert!(text.ends_with('…') && text.starts_with("éé"));
}

#[test]
fn a_far_away_cell_does_not_make_a_dense_sheet() {
    use rust_xlsxwriter::Workbook as Xlsx;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("far.xlsx");
    let mut wb = Xlsx::new();
    let ws = wb.add_worksheet();
    ws.write(0, 0, "007").unwrap();
    ws.write(1, 1, 2).unwrap();
    // XFD1048576: calamine's dense range would hold 17 billion cells.
    ws.write(1_048_575, 16_383, "far").unwrap();
    wb.save(&path).unwrap();

    let book = read_workbook(&path).unwrap();
    let sheet = &book.sheets[0];
    assert!(sheet.truncated);
    assert_eq!(sheet.rows.len(), 2);
    assert_eq!(sheet.rows[0], [json!("007"), json!(null)]);
    assert_eq!(sheet.rows[1][1].as_f64(), Some(2.0));
}
