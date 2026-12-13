//! Looking inside zip-based files for the viewer (T-089): the entry list of an archive, the
//! plain text of a docx or pptx, and the cells of an xlsx. Best effort: the XML is scanned
//! for the few tags that matter, not parsed in full, and every read is capped so a huge or
//! hostile file can't use much memory (zip bombs included: each entry is read through `take`).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Serialize;
use zip::ZipArchive;

const MAX_ENTRIES: usize = 500;
/// Largest XML part read.
const MAX_PART_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DOC_CHARS: usize = 200_000;
pub const MAX_SHEET_ROWS: usize = 2000;
pub const MAX_SHEET_COLS: usize = 60;
/// Longest text kept for one spreadsheet cell.
const MAX_CELL_CHARS: usize = 2000;
/// All the cell text one sheet read may hold, whatever the file says.
const MAX_SHEET_CHARS: usize = 2_000_000;
/// All the XML one command may decompress, over every part (a file of many parts is no way round the cap).
const MAX_TOTAL_BYTES: u64 = 24 * 1024 * 1024;
/// Slides read from one pptx.
const MAX_SLIDES: usize = 300;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveListing {
    pub entries: Vec<ArchiveEntry>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocText {
    pub kind: String,
    /// One string per paragraph (docx) or per slide (pptx).
    pub parts: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetData {
    pub sheet_names: Vec<String>,
    pub sheet: usize,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

fn open(path: &Path) -> Result<ZipArchive<File>, String> {
    let f = File::open(path).map_err(|e| format!("The file can't be read: {e}"))?;
    ZipArchive::new(f)
        .map_err(|_| "This isn't a zip-based file the hub can look inside.".to_string())
}

/// How much one command may still decompress.
struct Budget(u64);

fn read_part(zip: &mut ZipArchive<File>, name: &str, budget: &mut Budget) -> Option<String> {
    if budget.0 == 0 {
        return None;
    }
    let mut e = zip.by_name(name).ok()?;
    let mut buf = Vec::new();
    let cap = MAX_PART_BYTES.min(budget.0);
    e.by_ref().take(cap).read_to_end(&mut buf).ok()?;
    budget.0 -= buf.len() as u64;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn list_archive(path: &Path) -> Result<ArchiveListing, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "tar" | "gz" | "tgz" | "7z" | "rar" | "bz2" | "xz"
    ) {
        return Err(format!(
            "The hub can list .zip files, not .{ext} files. Open it in Windows to see what is inside."
        ));
    }
    let mut zip = open(path)?;
    let total = zip.len();
    let mut entries = Vec::new();
    for i in 0..total.min(MAX_ENTRIES) {
        if let Ok(e) = zip.by_index_raw(i) {
            entries.push(ArchiveEntry {
                name: e.name().map(|n| n.into_owned()).unwrap_or_default(),
                size: e.size(),
                is_dir: e.is_dir(),
            });
        }
    }
    Ok(ArchiveListing {
        entries,
        total,
        truncated: total > MAX_ENTRIES,
    })
}

// ---------------------------------------------------------------------------------------
// XML scanning

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // Only the next few bytes can hold the `;`: searching the whole rest made a long run of
        // `&` take forever.
        let Some(end) = rest
            .bytes()
            .take(12)
            .position(|b| b == b';')
            .filter(|e| *e <= 10)
        else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Text of every `<tag>...</tag>` (open tag may carry attributes) between `from` and the end.
fn texts_of(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        // `<w:t` must not match `<w:tbl`, `<w:tab/>`.
        let c = after.chars().next();
        if !matches!(c, Some('>') | Some(' ') | Some('/')) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        if after[..gt].ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(decode_entities(&body[..end]));
        rest = &body[end + close.len()..];
    }
    out
}

/// Paragraph texts: runs of `run_tag` joined, split at each `</para_tag>`.
fn paragraphs(xml: &str, para_tag: &str, run_tag: &str) -> Vec<String> {
    let close = format!("</{para_tag}>");
    xml.split(&close)
        .map(|chunk| texts_of(chunk, run_tag).concat())
        .filter(|p| !p.trim().is_empty())
        .collect()
}

pub fn doc_text(path: &Path) -> Result<DocText, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut zip = open(path)?;
    let mut budget = Budget(MAX_TOTAL_BYTES);
    let mut parts = Vec::new();
    let mut chars = 0usize;
    let mut truncated = false;
    let mut push = |p: String, parts: &mut Vec<String>| {
        chars += p.chars().count();
        parts.push(p);
        if chars > MAX_DOC_CHARS {
            truncated = true;
        }
        !truncated
    };
    match ext.as_str() {
        "docx" => {
            let xml = read_part(&mut zip, "word/document.xml", &mut budget)
                .ok_or("This Word file has no readable text.")?;
            for p in paragraphs(&xml, "w:p", "w:t") {
                if !push(p, &mut parts) {
                    break;
                }
            }
            Ok(DocText {
                kind: "docx".into(),
                parts,
                truncated,
            })
        }
        "pptx" => {
            let mut slides: Vec<(u32, String)> = zip
                .file_names()
                .filter_map(|n| {
                    let n = n.ok()?;
                    let num = n
                        .strip_prefix("ppt/slides/slide")?
                        .strip_suffix(".xml")?
                        .parse()
                        .ok()?;
                    Some((num, n.into_owned()))
                })
                .collect();
            slides.sort();
            let slides_cut = slides.len() > MAX_SLIDES;
            slides.truncate(MAX_SLIDES);
            if slides.is_empty() {
                return Err("This PowerPoint file has no readable slides.".into());
            }
            for (n, name) in slides {
                let xml = read_part(&mut zip, &name, &mut budget).unwrap_or_default();
                let body = paragraphs(&xml, "a:p", "a:t").join("\n");
                if !push(format!("Slide {n}\n{body}"), &mut parts) {
                    break;
                }
            }
            Ok(DocText {
                kind: "pptx".into(),
                parts,
                truncated: truncated || slides_cut,
            })
        }
        _ => Err("The hub can read the text of .docx and .pptx files.".into()),
    }
}

/// A cell's text, cut at `MAX_CELL_CHARS` characters.
fn clip(s: String) -> String {
    if s.chars().count() <= MAX_CELL_CHARS {
        s
    } else {
        s.chars().take(MAX_CELL_CHARS).collect()
    }
}

/// Column index from a cell reference such as `B7` or `AA3`.
pub fn col_index(cell_ref: &str) -> usize {
    cell_ref
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .fold(0usize, |acc, c| {
            acc * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1)
        })
        .saturating_sub(1)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let i = tag.find(&key)? + key.len();
    let rest = &tag[i..];
    Some(&rest[..rest.find('"')?])
}

pub fn read_sheet(path: &Path, sheet: usize) -> Result<SheetData, String> {
    let mut zip = open(path)?;
    let mut budget = Budget(MAX_TOTAL_BYTES);
    let shared: Vec<String> = read_part(&mut zip, "xl/sharedStrings.xml", &mut budget)
        .map(|xml| {
            xml.split("</si>")
                .filter(|c| c.contains("<si"))
                .map(|c| clip(texts_of(c, "t").concat()))
                .collect()
        })
        .unwrap_or_default();
    let mut sheet_files: Vec<(u32, String)> = zip
        .file_names()
        .filter_map(|n| {
            let n = n.ok()?;
            let num = n
                .strip_prefix("xl/worksheets/sheet")?
                .strip_suffix(".xml")?
                .parse()
                .ok()?;
            Some((num, n.into_owned()))
        })
        .collect();
    sheet_files.sort();
    if sheet_files.is_empty() {
        return Err("This spreadsheet has no readable sheet.".into());
    }
    let workbook = read_part(&mut zip, "xl/workbook.xml", &mut budget).unwrap_or_default();
    let mut names: Vec<String> = workbook
        .split("<sheet ")
        .skip(1)
        .filter_map(|c| attr(c, "name").map(decode_entities))
        .collect();
    while names.len() < sheet_files.len() {
        names.push(format!("Sheet{}", names.len() + 1));
    }
    names.truncate(sheet_files.len());
    let idx = sheet.min(sheet_files.len() - 1);
    let xml =
        read_part(&mut zip, &sheet_files[idx].1, &mut budget).ok_or("The sheet can't be read.")?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut truncated = false;
    let mut chars_left = MAX_SHEET_CHARS;
    'rows: for row_xml in xml.split("</row>") {
        if !row_xml.contains("<row") {
            continue;
        }
        if rows.len() >= MAX_SHEET_ROWS {
            truncated = true;
            break;
        }
        let mut row: Vec<String> = Vec::new();
        for cell_xml in row_xml.split("</c>") {
            let Some(start) = cell_xml.rfind("<c ").or_else(|| cell_xml.rfind("<c>")) else {
                continue;
            };
            let cell = &cell_xml[start..];
            let Some(gt) = cell.find('>') else { continue };
            let head = &cell[..gt];
            let col = attr(head, "r").map(col_index).unwrap_or(row.len());
            if col >= MAX_SHEET_COLS {
                truncated = true;
                continue;
            }
            let body = &cell[gt + 1..];
            let value = match attr(head, "t") {
                Some("s") => texts_of(body, "v")
                    .first()
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .and_then(|i| shared.get(i).cloned())
                    .unwrap_or_default(),
                Some("inlineStr") => texts_of(body, "t").concat(),
                _ => texts_of(body, "v").into_iter().next().unwrap_or_default(),
            };
            let value = clip(value);
            // Many cells can point at one long shared string: count what is kept, not what is read.
            let len = value.chars().count();
            if len > chars_left {
                truncated = true;
                rows.push(row);
                break 'rows;
            }
            chars_left -= len;
            while row.len() <= col {
                row.push(String::new());
            }
            row[col] = value;
        }
        rows.push(row);
    }
    Ok(SheetData {
        sheet_names: names,
        sheet: idx,
        rows,
        truncated,
    })
}
