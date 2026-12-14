use std::fs;
use std::io::Write;
use std::path::PathBuf;

use super::docs;
use super::*;

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(root.join("src/billing")).unwrap();
    fs::write(
        root.join("src/billing/webhooks.ts"),
        "export const a = 1;\n",
    )
    .unwrap();
    fs::write(root.join("README.md"), "# Hi\n").unwrap();
    fs::write(root.join(".env"), "KEY=1\n").unwrap();
    (dir, root)
}

fn zip_of(path: &std::path::Path, files: &[(&str, &str)]) {
    let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (name, body) in files {
        w.start_file(*name, opts).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn every_path_shape_reaches_the_same_file() {
    let (_d, root) = folder();
    let abs = normalize_git_path(&root).to_string_lossy().into_owned();
    let shapes = [
        "src/billing/webhooks.ts".to_string(),
        "./src/billing/webhooks.ts".to_string(),
        "src\\billing\\webhooks.ts".to_string(),
        "`src/billing/webhooks.ts`".to_string(),
        format!("{abs}\\src\\billing\\webhooks.ts"),
        format!("{}/src/billing/webhooks.ts", abs.replace('\\', "/")),
        format!("{}\\SRC\\billing\\webhooks.ts", abs.to_uppercase()),
    ];
    for s in shapes {
        let p = probe_one(&root, &s);
        // Windows paths only resolve on Windows; on other systems they are "outside".
        if cfg!(windows) || !is_windows_absolute(&s) {
            assert_eq!(p.state, ProbeState::File, "{s}");
            assert_eq!(
                p.rel.as_deref().map(|r| r.to_lowercase()),
                Some("src/billing/webhooks.ts".into()),
                "{s}"
            );
            assert!(p.size > 0);
        }
    }
}

#[test]
fn file_uris_are_decoded() {
    assert_eq!(
        clean_input("file:///C:/My%20Docs/a.txt"),
        "C:/My Docs/a.txt"
    );
    assert_eq!(clean_input("  \"a b.txt\" "), "a b.txt");
}

#[test]
fn missing_outside_and_secret_files_get_a_reason() {
    let (_d, root) = folder();
    let missing = probe_one(&root, "old-notes.txt");
    assert_eq!(missing.state, ProbeState::Missing);
    assert!(missing.reason.unwrap().contains("isn't on disk"));

    for s in [
        "../x.txt",
        "src/../../x.txt",
        "C:\\Windows\\win.ini",
        "/etc/passwd",
        "\\\\server\\share\\a.txt",
    ] {
        let p = probe_one(&root, s);
        assert_eq!(p.state, ProbeState::Outside, "{s}");
        assert!(p.reason.unwrap().contains("outside"));
    }
    for s in [
        ".env",
        "sub/.env.local",
        "keys/server.pem",
        ".git/config",
        "id_rsa",
        "~/.ssh/id_ed25519",
    ] {
        assert!(
            matches!(
                probe_one(&root, s).state,
                ProbeState::Blocked | ProbeState::Outside
            ),
            "{s}"
        );
    }
    assert_eq!(probe_one(&root, ".env").state, ProbeState::Blocked);
    assert_eq!(probe_one(&root, "src").state, ProbeState::Dir);
    assert!(resolve_file(&root, ".env").is_err());
}

#[test]
fn secret_names() {
    assert!(is_secret_path(".env"));
    assert!(is_secret_path("app/.env.production"));
    assert!(!is_secret_path(".env.example"));
    assert!(is_secret_path("a/b/cert.PEM"));
    assert!(is_secret_path("id_rsa"));
    assert!(!is_secret_path("id_rsa.pub"));
    assert!(is_secret_path("x/.aws/config"));
    assert!(!is_secret_path("src/environment.ts"));
}

#[test]
fn long_text_is_cut_and_says_so() {
    let (_d, root) = folder();
    let big = "é".repeat(50_000); // 100 000 bytes, two per character
    fs::write(root.join("big.txt"), &big).unwrap();
    let (_, full) = resolve_file(&root, "big.txt").unwrap();
    let s = read_slice(&full, 1001).unwrap(); // cuts inside a character
    assert!(s.truncated);
    assert_eq!(s.size, 100_000);
    assert!(!s.text.contains('\u{fffd}'));
    assert_eq!(s.text.chars().count(), 500);
    let all = read_slice(&full, MAX_TEXT_BYTES).unwrap();
    assert!(!all.truncated);
}

#[test]
fn binary_files_are_flagged() {
    let (_d, root) = folder();
    fs::write(root.join("a.bin"), [0u8, 1, 2, 3]).unwrap();
    let (_, full) = resolve_file(&root, "a.bin").unwrap();
    assert!(read_slice(&full, 100).unwrap().binary);
}

#[test]
fn archives_list_their_entries_and_unknown_kinds_say_so() {
    let (_d, root) = folder();
    zip_of(
        &root.join("a.zip"),
        &[("one.txt", "1"), ("dir/two.txt", "22")],
    );
    let l = docs::list_archive(&root.join("a.zip")).unwrap();
    assert_eq!(l.total, 2);
    assert_eq!(l.entries[1].name, "dir/two.txt");
    assert_eq!(l.entries[1].size, 2);
    fs::write(root.join("a.7z"), "x").unwrap();
    assert!(
        docs::list_archive(&root.join("a.7z"))
            .unwrap_err()
            .contains("zip")
    );
    fs::write(root.join("bad.zip"), "not a zip").unwrap();
    assert!(docs::list_archive(&root.join("bad.zip")).is_err());
}

#[test]
fn docx_and_pptx_text() {
    let (_d, root) = folder();
    zip_of(
        &root.join("a.docx"),
        &[(
            "word/document.xml",
            r#"<w:document><w:body><w:p><w:r><w:t>Hello </w:t></w:r><w:r><w:t xml:space="preserve">&amp; world</w:t></w:r></w:p><w:p><w:tbl/><w:r><w:t>Second</w:t></w:r></w:p></w:body></w:document>"#,
        )],
    );
    let d = docs::doc_text(&root.join("a.docx")).unwrap();
    assert_eq!(d.parts, ["Hello & world", "Second"]);
    zip_of(
        &root.join("a.pptx"),
        &[
            (
                "ppt/slides/slide2.xml",
                "<p><a:p><a:r><a:t>Two</a:t></a:r></a:p></p>",
            ),
            (
                "ppt/slides/slide1.xml",
                "<p><a:p><a:r><a:t>One</a:t></a:r></a:p></p>",
            ),
        ],
    );
    let d = docs::doc_text(&root.join("a.pptx")).unwrap();
    assert_eq!(d.parts, ["Slide 1\nOne", "Slide 2\nTwo"]);
}

#[test]
fn xlsx_cells_with_gaps_and_shared_strings() {
    let (_d, root) = folder();
    zip_of(
        &root.join("a.xlsx"),
        &[
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Failures" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/sharedStrings.xml",
                "<sst><si><t>id</t></si><si><t>C:\\a\\very\\long\\path</t></si></sst>",
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>tries</t></is></c></row><row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"/><c r="C2"><v>5</v></c></row></sheetData></worksheet>"#,
            ),
        ],
    );
    let s = docs::read_sheet(&root.join("a.xlsx"), 0).unwrap();
    assert_eq!(s.sheet_names, ["Failures"]);
    assert_eq!(s.rows[0], ["id", "", "tries"]);
    assert_eq!(s.rows[1], ["C:\\a\\very\\long\\path", "", "5"]);
    assert_eq!(docs::col_index("AA3"), 26);
}

#[test]
fn entities_decode() {
    assert_eq!(
        docs::decode_entities("a &lt;b&gt; &amp; &#65;&#x42; &bogus; &"),
        "a <b> & AB &bogus; &"
    );
}

// ---- review fixes (T-089) ----

#[test]
fn a_percent_before_a_multibyte_letter_does_not_panic() {
    // `%a` then `é`: slicing the string by bytes used to cut the letter in two and abort the app.
    for input in [
        "file:///C:/a%a\u{e9}.txt",
        "file:///C:/b%z\u{e9}.md",
        "file:///C:/c%",
        "file:///C:/d%4",
        "file:///C:/e%\u{e9}\u{e9}",
        "file:///C:/f%41%4",
    ] {
        let _ = clean_input(input);
    }
    assert_eq!(clean_input("file:///C:/f%41.txt"), "C:/fA.txt");
}

#[test]
fn alternate_data_streams_and_odd_names_are_blocked() {
    let (_d, root) = folder();
    fs::write(root.join("server.pem"), "k").unwrap();
    for p in [
        ".env::$DATA",
        "server.pem::$DATA",
        ".git::$INDEX_ALLOCATION/config",
        "README.md:hidden",
        "README.md.",
    ] {
        let probe = probe_one(&root, p);
        assert_eq!(probe.state, ProbeState::Blocked, "{p}");
        assert!(resolve_file(&root, p).is_err(), "{p}");
    }
}

#[test]
fn a_secret_reached_through_a_short_name_or_junction_is_blocked() {
    let (_d, root) = folder();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".git/config"), "x").unwrap();
    // Whatever name resolves to `.env` on disk, the answer is the same.
    assert!(resolve_file(&root, ".env").is_err());
    assert!(resolve_file(&root, "src/billing/../../.env").is_err());
    #[cfg(windows)]
    {
        let link = root.join("docs");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(root.join(".git"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if made {
            assert!(resolve_file(&root, "docs/config").is_err());
            assert_ne!(probe_one(&root, "docs/config").state, ProbeState::File);
        }
        let short = root.join("ENV~1");
        if short.exists() {
            assert!(resolve_file(&root, "ENV~1").is_err());
        }
    }
}

#[test]
fn a_pdf_that_is_really_a_web_page_is_not_served() {
    let (_d, root) = folder();
    fs::write(root.join("report.pdf"), "<html><script>fetch('x')</script>").unwrap();
    fs::write(root.join("real.pdf"), "%PDF-1.7\n1 0 obj\n").unwrap();
    fs::write(root.join("notes.txt"), "hello").unwrap();
    fs::write(root.join("page.png"), "<html>").unwrap();
    assert!(check_servable(&root.join("report.pdf")).is_err());
    assert!(check_servable(&root.join("real.pdf")).is_ok());
    assert!(check_servable(&root.join("notes.txt")).is_err());
    assert!(check_servable(&root.join("page.png")).is_err());
}

#[test]
fn many_cells_pointing_at_one_huge_string_stay_small() {
    let (_d, root) = folder();
    let big = "x".repeat(6 * 1024 * 1024);
    let mut sheet = String::from("<worksheet><sheetData>");
    for r in 1..=2000 {
        sheet.push_str(&format!("<row r=\"{r}\">"));
        for c in 0..60 {
            let col = (b'A' + (c % 26) as u8) as char;
            sheet.push_str(&format!("<c r=\"{col}{r}\" t=\"s\"><v>0</v></c>"));
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let shared = format!("<sst><si><t>{big}</t></si></sst>");
    let path = root.join("bomb.xlsx");
    zip_of(
        &path,
        &[
            ("xl/sharedStrings.xml", shared.as_str()),
            ("xl/worksheets/sheet1.xml", sheet.as_str()),
        ],
    );
    let started = std::time::Instant::now();
    let data = docs::read_sheet(&path, 0).unwrap();
    assert!(started.elapsed().as_secs() < 20);
    let kept: usize = data.rows.iter().flatten().map(|c| c.chars().count()).sum();
    assert!(kept <= 2_000_000, "kept {kept} characters");
    assert!(data.truncated);
}

#[test]
fn a_long_run_of_ampersands_decodes_in_linear_time() {
    let text = "&".repeat(2_000_000);
    let started = std::time::Instant::now();
    let out = docs::decode_entities(&text);
    assert_eq!(out.len(), text.len());
    assert!(started.elapsed().as_secs() < 5);
}
