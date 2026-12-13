//! Data artifacts (T-068): SQLite databases and spreadsheets, read in the core so the UI
//! never parses binary formats.
//!
//! SQLite files open read-only (`SQLITE_OPEN_READ_ONLY`, `query_only`, no ATTACH, no
//! extensions), queries that would write are refused before they run, and every query is
//! interrupted after `QUERY_TIMEOUT`. Spreadsheets (.xlsx, .xlsm) are read with
//! calamine: values plus formulas, streamed cell by cell and capped so a
//! huge or hostile sheet can't flood memory or the UI.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use calamine::{Data, Reader, Xlsx};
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
/// Uncompressed bytes a workbook's zip may declare for one part and for all parts.
const MAX_SHEET_PART: u64 = 256 * 1024 * 1024;
const MAX_SHEET_UNPACKED: u64 = 512 * 1024 * 1024;
/// Cells looked at per sheet before the rest is left out (cells past the caps included).
const MAX_SHEET_SCAN: usize = 2_000_000;
/// Bytes SQLite may build for one string or blob (`SQLITE_LIMIT_LENGTH`). A query like
/// `SELECT zeroblob(1e9)` fails instead of allocating a gigabyte.
const MAX_SQL_VALUE: i32 = 4 * 1024 * 1024;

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
    let _ = conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_SQL_VALUE);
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
        ValueRef::Text(t) => Value::String(clip_bytes(t)),
        ValueRef::Blob(b) => Value::String(format!("<blob {} bytes>", b.len())),
    }
}

/// `clip` for raw text bytes, cut before converting: a cell can be megabytes, and only
/// the first `MAX_CELL_CHARS` characters (at most 4 bytes each) are ever shown.
fn clip_bytes(t: &[u8]) -> String {
    let cap = MAX_CELL_CHARS * 4;
    if t.len() <= cap {
        return clip(&String::from_utf8_lossy(t));
    }
    let head = String::from_utf8_lossy(&t[..cap]);
    let mut out: String = head
        .trim_end_matches('\u{fffd}')
        .chars()
        .take(MAX_CELL_CHARS)
        .collect();
    out.push('…');
    out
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

/// Refuses a workbook whose zip parts declare more than `MAX_SHEET_PART` uncompressed
/// bytes alone or `MAX_SHEET_UNPACKED` together: a small file can expand to gigabytes.
fn check_unpacked(path: &Path) -> Result<(), String> {
    let too_big =
        || "This workbook expands to too much data to show here; open it in Excel.".to_string();
    let file = std::fs::File::open(path).map_err(|e| format!("The file can't be read: {e}"))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|_| "This isn't an Excel workbook (.xlsx).".to_string())?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let size = zip.by_index_raw(i).map_err(|e| e.to_string())?.size();
        total = total.saturating_add(size);
        if size > MAX_SHEET_PART || total > MAX_SHEET_UNPACKED {
            return Err(too_big());
        }
    }
    Ok(())
}

/// Reads an .xlsx/.xlsm workbook. Cells are streamed one by one and only those inside
/// `MAX_SHEET_ROWS` × `MAX_SHEET_COLS` are kept, so a sheet that declares (or holds) a cell
/// at XFD1048576 never makes a dense range: calamine's `worksheet_range` would allocate
/// every cell between A1 and the last one (up to 100 million).
pub fn read_workbook(path: &Path) -> Result<Workbook, String> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_SHEET_FILE {
        return Err(format!(
            "The file is {} MB; spreadsheets over {} MB open in their Windows app.",
            size / (1024 * 1024),
            MAX_SHEET_FILE / (1024 * 1024)
        ));
    }
    check_unpacked(path)?;
    let mut wb: Xlsx<_> = calamine::open_workbook(path)
        .map_err(|e| format!("The spreadsheet couldn't be read: {e}"))?;
    let mut sheets = Vec::new();
    for name in wb.sheet_names() {
        let Ok(mut cells) = wb.worksheet_cells_reader(&name) else {
            continue;
        };
        let mut rows: Vec<Vec<Value>> = Vec::new();
        let mut found: Vec<(usize, usize, String)> = Vec::new();
        let mut truncated = false;
        let mut scanned = 0usize;
        loop {
            let cell = match cells.next_cell_with_formula() {
                Ok(Some(cell)) => cell,
                Ok(None) => break,
                // Keep what was read; the rest of a damaged sheet is left out.
                Err(_) => {
                    truncated = true;
                    break;
                }
            };
            scanned += 1;
            if scanned > MAX_SHEET_SCAN {
                truncated = true;
                break;
            }
            let (r, c) = (cell.pos.0 as usize, cell.pos.1 as usize);
            if r >= MAX_SHEET_ROWS || c >= MAX_SHEET_COLS {
                truncated = true;
                continue;
            }
            let value = sheet_value(&Data::from(cell.value));
            let formula = cell.formula.filter(|f| !f.is_empty());
            if let Some(f) = formula {
                let f = if f.starts_with('=') {
                    f
                } else {
                    format!("={f}")
                };
                found.push((r, c, clip(&f)));
            }
            if value.is_null() {
                continue;
            }
            if rows.len() <= r {
                rows.resize_with(r + 1, Vec::new);
            }
            if rows[r].len() <= c {
                rows[r].resize(c + 1, Value::Null);
            }
            rows[r][c] = value;
        }
        // Trailing empty rows and columns (styled but blank) aren't worth showing.
        while rows.last().is_some_and(|r| r.iter().all(Value::is_null)) {
            rows.pop();
        }
        let width = rows
            .iter()
            .map(|r| r.iter().rposition(|v| !v.is_null()).map_or(0, |i| i + 1))
            .max()
            .unwrap_or(0);
        for r in rows.iter_mut() {
            r.resize(width, Value::Null);
        }
        let mut formulas = Vec::new();
        for (r, c, f) in found {
            if r < rows.len() && c < width {
                formulas.push((r, c, f));
            } else {
                truncated = true;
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
