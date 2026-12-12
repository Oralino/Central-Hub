//! Data artifacts (T-068): SQLite databases and spreadsheets, read in the core so the UI
//! never parses binary formats.
//!
//! SQLite files open read-only (`SQLITE_OPEN_READ_ONLY`, `query_only`, no ATTACH, no
//! extensions), queries that would write are refused before they run, and every query is
//! interrupted after `QUERY_TIMEOUT`. Spreadsheets (.xlsx, .xlsm, .xls, .ods) are read with
//! calamine: values plus formulas, capped so a huge sheet can't flood the UI.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use calamine::{Data, Reader};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;

use super::{resolve_in_root, resolve_root};

/// Rows a query returns to the UI; the rest is counted as cut.
pub const MAX_QUERY_ROWS: usize = 1000;
/// Characters kept per text cell.
const MAX_CELL_CHARS: usize = 2000;
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);
/// Spreadsheet caps per sheet.
pub const MAX_SHEET_ROWS: usize = 5000;
pub const MAX_SHEET_COLS: usize = 200;
/// Largest spreadsheet file read (bytes).
const MAX_SHEET_FILE: u64 = 64 * 1024 * 1024;

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SqliteColumn {
    pub name: String,
    /// Declared type, upper case ("INTEGER", "TEXT"); empty when none was declared.
    pub decl_type: String,
    pub pk: bool,
    pub not_null: bool,
    /// `table.column` this column references, when it is a foreign key.
    pub references: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SqliteTable {
    pub name: String,
    /// "table" or "view".
    pub kind: String,
    /// Row count; None when counting took too long or failed (views that error).
    pub rows: Option<u64>,
    pub columns: Vec<SqliteColumn>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteSchema {
    pub sqlite_version: String,
    pub size: u64,
    pub tables: Vec<SqliteTable>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// Rows past `MAX_QUERY_ROWS` were left out.
    pub truncated: bool,
    pub ms: u64,
}

fn open_read_only(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("The database couldn't be opened: {e}"))?;
    // No other database files can be reached through this connection.
    let _ = conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0);
    conn.pragma_update(None, "query_only", true)
        .map_err(|e| format!("The database couldn't be opened read-only: {e}"))?;
    // Fail fast instead of waiting when the app that owns the file holds a write lock.
    let _ = conn.busy_timeout(Duration::from_millis(500));
    // A quick sanity read: a file that isn't SQLite fails here with a clear message.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|e| format!("This isn't a readable SQLite database: {e}"))?;
    Ok(conn)
}

/// Runs `f` with the connection, interrupting whatever SQLite is doing after `limit`.
fn with_deadline<T>(conn: &Connection, limit: Duration, f: impl FnOnce(&Connection) -> T) -> T {
    let handle = conn.get_interrupt_handle();
    let (done, wait) = mpsc::channel::<()>();
    let timer = std::thread::spawn(move || {
        if wait.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
            handle.interrupt();
        }
    });
    let out = f(conn);
    let _ = done.send(());
    let _ = timer.join();
    out
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn columns_of(conn: &Connection, table: &str) -> Vec<SqliteColumn> {
    let mut fks = std::collections::HashMap::new();
    if let Ok(mut st) = conn.prepare(&format!("PRAGMA foreign_key_list({})", quote_ident(table))) {
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(3)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(4)?,
            ))
        });
        if let Ok(rows) = rows {
            for (from, to_table, to_col) in rows.flatten() {
                let target = match to_col {
                    Some(c) => format!("{to_table}.{c}"),
                    None => to_table,
                };
                fks.insert(from, target);
            }
        }
    }
    let Ok(mut st) = conn.prepare(&format!("PRAGMA table_info({})", quote_ident(table))) else {
        return Vec::new();
    };
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            r.get::<_, i64>(3)? != 0,
            r.get::<_, i64>(5)? != 0,
        ))
    });
    let Ok(rows) = rows else {
        return Vec::new();
    };
    rows.flatten()
        .map(|(name, decl, not_null, pk)| SqliteColumn {
            references: fks.get(&name).cloned(),
            decl_type: decl.to_uppercase(),
            pk,
            not_null,
            name,
        })
        .collect()
}

pub fn sqlite_schema(path: &Path) -> Result<SqliteSchema, String> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let conn = open_read_only(path)?;
    let sqlite_version: String = conn
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .unwrap_or_default();
    let mut st = conn
        .prepare(
            "SELECT name, type FROM sqlite_master WHERE type IN ('table','view') \
             AND name NOT LIKE 'sqlite_%' ORDER BY type, name",
        )
        .map_err(|e| e.to_string())?;
    let names: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    drop(st);
    // Counting all tables shares one budget, so a huge database still opens quickly.
    let started = Instant::now();
    let budget = Duration::from_secs(3);
    let tables = names
        .into_iter()
        .map(|(name, kind)| {
            let left = budget.saturating_sub(started.elapsed());
            let rows = if kind == "table" && !left.is_zero() {
                with_deadline(&conn, left, |c| {
                    c.query_row(
                        &format!("SELECT count(*) FROM {}", quote_ident(&name)),
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                    .map(|n| n.max(0) as u64)
                })
            } else {
                None
            };
            SqliteTable {
                columns: columns_of(&conn, &name),
                name,
                kind,
                rows,
            }
        })
        .collect();
    Ok(SqliteSchema {
        sqlite_version,
        size,
        tables,
    })
}

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(f.to_string())),
        ValueRef::Text(t) => Value::String(clip(&String::from_utf8_lossy(t))),
        ValueRef::Blob(b) => Value::String(format!("<blob {} bytes>", b.len())),
    }
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_CELL_CHARS {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(MAX_CELL_CHARS).collect();
        out.push('…');
        out
    }
}

/// Runs one read-only statement. Statements that would change the file are refused before
/// they run, so the owner's data can't be modified from the panel.
pub fn sqlite_query(path: &Path, sql: &str) -> Result<QueryResult, String> {
    sqlite_query_within(path, sql, QUERY_TIMEOUT)
}

pub fn sqlite_query_within(path: &Path, sql: &str, limit: Duration) -> Result<QueryResult, String> {
    let sql = sql.trim().trim_end_matches(';').trim();
    if sql.is_empty() {
        return Err("Write a query first.".into());
    }
    let conn = open_read_only(path)?;
    let started = Instant::now();
    with_deadline(&conn, limit, |conn| {
        let mut st = conn.prepare(sql).map_err(|e| e.to_string())?;
        if !st.readonly() {
            return Err("This view is read-only: only queries that read data can run.".into());
        }
        let columns: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
        let n = columns.len();
        let mut rows = Vec::new();
        let mut truncated = false;
        let mut it = st.query([]).map_err(|e| e.to_string())?;
        loop {
            match it.next() {
                Ok(Some(row)) => {
                    if rows.len() == MAX_QUERY_ROWS {
                        truncated = true;
                        break;
                    }
                    let mut out = Vec::with_capacity(n);
                    for i in 0..n {
                        out.push(row.get_ref(i).map(cell).unwrap_or(Value::Null));
                    }
                    rows.push(out);
                }
                Ok(None) => break,
                Err(rusqlite::Error::SqliteFailure(e, _))
                    if e.code == rusqlite::ErrorCode::OperationInterrupted =>
                {
                    return Err(format!(
                        "The query took longer than {} s and was stopped.",
                        limit.as_secs_f32()
                    ));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(QueryResult {
            columns,
            rows,
            truncated,
            ms: started.elapsed().as_millis() as u64,
        })
    })
}

// ---------------------------------------------------------------------------------------
// Spreadsheets

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub name: String,
    /// Row-major values from A1; empty cells are null. Dates are ISO strings.
    pub rows: Vec<Vec<Value>>,
    /// Formulas as `[row, col, "=SUM(A1:A3)"]`, positions as in `rows`.
    pub formulas: Vec<(usize, usize, String)>,
    /// Rows or columns past the caps were left out.
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub size: u64,
}

fn sheet_value(d: &Data) -> Value {
    match d {
        Data::Empty => Value::Null,
        Data::Int(i) => Value::from(*i),
        Data::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Data::String(s) => Value::String(clip(s)),
        Data::Bool(b) => Value::Bool(*b),
        Data::DateTime(dt) => {
            if dt.is_duration() {
                return serde_json::Number::from_f64(dt.as_f64())
                    .map(Value::Number)
                    .unwrap_or(Value::Null);
            }
            let (y, mo, d, h, mi, s, _) = dt.to_ymd_hms_milli();
            if h == 0 && mi == 0 && s == 0 {
                Value::String(format!("{y:04}-{mo:02}-{d:02}"))
            } else if dt.as_f64() < 1.0 {
                Value::String(format!("{h:02}:{mi:02}:{s:02}"))
            } else {
                Value::String(format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}"))
            }
        }
        Data::DateTimeIso(s) | Data::DurationIso(s) => Value::String(s.clone()),
        Data::Error(e) => Value::String(format!("#{e}").replacen("##", "#", 1)),
    }
}

pub fn read_workbook(path: &Path) -> Result<Workbook, String> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_SHEET_FILE {
        return Err(format!(
            "The file is {} MB; spreadsheets over {} MB open in their Windows app.",
            size / (1024 * 1024),
            MAX_SHEET_FILE / (1024 * 1024)
        ));
    }
    let mut wb = calamine::open_workbook_auto(path)
        .map_err(|e| format!("The spreadsheet couldn't be read: {e}"))?;
    let mut sheets = Vec::new();
    for name in wb.sheet_names() {
        let Ok(range) = wb.worksheet_range(&name) else {
            continue;
        };
        let (r0, c0) = range
            .start()
            .map(|(r, c)| (r as usize, c as usize))
            .unwrap_or((0, 0));
        let (h, w) = range.get_size();
        let mut truncated = r0 + h > MAX_SHEET_ROWS || c0 + w > MAX_SHEET_COLS;
        let rows_n = (r0 + h).min(MAX_SHEET_ROWS);
        let cols_n = (c0 + w).min(MAX_SHEET_COLS);
        let mut rows = vec![vec![Value::Null; cols_n]; rows_n];
        for (r, c, d) in range.used_cells() {
            let (r, c) = (r0 + r, c0 + c);
            if r < rows_n && c < cols_n {
                rows[r][c] = sheet_value(d);
            }
        }
        // Trailing empty columns and rows (styled but blank) aren't worth showing.
        while rows.last().is_some_and(|r| r.iter().all(Value::is_null)) {
            rows.pop();
        }
        let width = rows
            .iter()
            .map(|r| r.iter().rposition(|v| !v.is_null()).map_or(0, |i| i + 1))
            .max()
            .unwrap_or(0);
        for r in rows.iter_mut() {
            r.truncate(width);
        }
        let mut formulas = Vec::new();
        if let Ok(f) = wb.worksheet_formula(&name) {
            let (fr0, fc0) = f
                .start()
                .map(|(r, c)| (r as usize, c as usize))
                .unwrap_or((0, 0));
            for (r, c, text) in f.used_cells() {
                let (r, c) = (fr0 + r, fc0 + c);
                if text.is_empty() {
                    continue;
                }
                if r < rows.len() && c < width {
                    let text = if text.starts_with('=') {
                        text.clone()
                    } else {
                        format!("={text}")
                    };
                    formulas.push((r, c, clip(&text)));
                } else {
                    truncated = true;
                }
            }
        }
        sheets.push(Sheet {
            name,
            rows,
            formulas,
            truncated,
        });
    }
    Ok(Workbook { sheets, size })
}

// ---------------------------------------------------------------------------------------
// Commands

#[tauri::command(async)]
pub fn artifact_sqlite_schema(root: String, path: String) -> Result<SqliteSchema, String> {
    let root = resolve_root(&root)?;
    sqlite_schema(&resolve_in_root(&root, &path, true)?)
}

#[tauri::command(async)]
pub fn artifact_sqlite_query(
    root: String,
    path: String,
    sql: String,
) -> Result<QueryResult, String> {
    let root = resolve_root(&root)?;
    sqlite_query(&resolve_in_root(&root, &path, true)?, &sql)
}

#[tauri::command(async)]
pub fn artifact_read_workbook(root: String, path: String) -> Result<Workbook, String> {
    let root = resolve_root(&root)?;
    read_workbook(&resolve_in_root(&root, &path, true)?)
}
