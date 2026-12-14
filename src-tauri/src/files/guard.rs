//! The one place that decides which files the hub may show, serve or open (T-089, and the
//! composer's `@` list, T-089). Pure functions over paths and bytes, so the rules are tested
//! without a window. Nothing here touches the disk except `check_resolved`, which only reads.

use std::path::Path;

/// Folders that never open, wherever they are.
const SECRET_DIRS: [&str; 7] = [
    ".ssh", ".aws", ".gnupg", ".git", ".kube", ".docker", ".azure",
];
/// Suffixes of key and store files.
const SECRET_SUFFIXES: [&str; 11] = [
    ".p8",
    ".gpg",
    ".pem",
    ".key",
    ".pfx",
    ".p12",
    ".keystore",
    ".kdbx",
    ".ppk",
    ".jks",
    ".tfvars",
];
const SECRET_PREFIXES: [&str; 4] = ["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"];
/// Whole file names.
const SECRET_NAMES: [&str; 20] = [
    ".credentials.json",
    ".claude.json",
    "_netrc",
    "hosts.yml",
    "application_default_credentials.json",
    "access_tokens.db",
    ".envrc",
    ".dev.vars",
    "token.json",
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".pgpass",
    ".htpasswd",
    ".git-credentials",
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.toml",
    "terraform.tfstate",
];

/// Names the viewer and the `@` list never offer, whatever folder they are in. `rel` is a path
/// relative to the chat's folder, with either kind of slash.
pub fn is_secret_path(rel: &str) -> bool {
    let lower = rel.replace('\\', "/").to_lowercase();
    if lower.split('/').any(|c| SECRET_DIRS.contains(&c)) {
        return true;
    }
    let name = lower.rsplit('/').next().unwrap_or("");
    let templated =
        name.ends_with(".example") || name.ends_with(".sample") || name.ends_with(".template");
    if (name == ".env" || name.starts_with(".env.")) && !templated {
        return true;
    }
    if SECRET_SUFFIXES.iter().any(|s| name.ends_with(s)) {
        return true;
    }
    if SECRET_PREFIXES.iter().any(|p| name.starts_with(p)) && !name.ends_with(".pub") {
        return true;
    }
    // Google OAuth clients and service accounts: `client_secret_123.json`, `service-account-x.json`.
    if (name.starts_with("client_secret") || name.starts_with("service-account"))
        && name.ends_with(".json")
    {
        return true;
    }
    SECRET_NAMES.contains(&name)
}

/// A path part Windows reads differently from what it looks like: `name:stream` (an NTFS
/// alternate data stream, `.env::$DATA`) or a part with `:` anywhere. Returns why it is refused.
pub fn odd_component(rel: &str) -> Option<String> {
    let bad = rel
        .replace('\\', "/")
        .split('/')
        .any(|c| c != "." && (c.contains(':') || c.ends_with('.') || c.ends_with(' ')));
    bad.then(|| {
        "This path has a part Windows reads in a special way (a colon, or a trailing dot or space), so the hub doesn't open it.".to_string()
    })
}

/// After the path is resolved on disk: the real location (links, junctions and 8.3 short names
/// all resolved) must still be inside the folder and must not be a secret. `ENV~1` and a junction
/// named `docs` that points at `.git` are caught here, because the canonical path says `.env`
/// and `.git`.
pub fn check_resolved(root: &Path, full: &Path) -> Result<(), String> {
    let canon_root = std::fs::canonicalize(root).map_err(|_| "The folder can't be read.")?;
    let canon = std::fs::canonicalize(full).map_err(|_| "This file can't be read.")?;
    let rel = canon
        .strip_prefix(&canon_root)
        .map_err(|_| "This file is outside the chat's folder, so the hub doesn't open it.")?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    if is_secret_path(&rel) {
        return Err(
            "The hub never opens secret files such as .env files, keys or credentials.".into(),
        );
    }
    Ok(())
}

/// The chat folder the page names, checked before the disk is touched: a full local path (not a
/// network path: reading one would sign in to that server), a real folder, and not inside a place
/// that holds secrets (`~/.ssh`, a repository's `.git`). The viewer commands resolve their root here.
pub fn checked_root(root: &str) -> Result<std::path::PathBuf, String> {
    crate::artifacts::resolve_root(root)
}

/// The text of a folder the page named, checked before the disk is touched (canonicalizing a network
/// path would sign in to that server): a full local drive path, optionally in the `\\?\C:\` form, with
/// no `..`. Returns the path to use.
pub fn pre_check_root(root: &str) -> Result<String, String> {
    let text = root.trim();
    let rest = text.strip_prefix("\\\\?\\").unwrap_or(text);
    let b = rest.as_bytes();
    let drive = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    if !drive {
        return Err("This isn't a folder on a local drive, so the hub doesn't open it.".into());
    }
    if rest.split(['/', '\\']).any(|c| c == "..") {
        return Err("This isn't a folder the hub may use.".into());
    }
    Ok(rest.to_string())
}

/// The folder after it is resolved on disk: not a network location, not inside a place that holds
/// secrets (`~/.ssh`, a repository's `.git`, `.kube`, `.azure`).
pub fn post_check_root(canon: &Path) -> Result<(), String> {
    let shown = canon.to_string_lossy().to_lowercase();
    if shown.starts_with("\\\\?\\unc\\") {
        return Err("Network folders aren't opened here.".into());
    }
    if shown
        .trim_start_matches("\\\\?\\")
        .split('\\')
        .any(|c| SECRET_DIRS.contains(&c))
    {
        return Err("This folder holds secrets, so the hub doesn't open files from it.".into());
    }
    Ok(())
}

/// Files Windows would run or load as a program or script when opened. The viewer's Open button
/// refuses them: a model can write any file, and one click must not run it.
pub fn is_runnable(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if ext == name.to_lowercase() {
        return false;
    }
    matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msp"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "hta"
            | "lnk"
            | "url"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "ps1"
            | "psm1"
            | "reg"
            | "jar"
            | "cpl"
            | "dll"
            | "sys"
            | "appx"
            | "msix"
            | "gadget"
            | "application"
            | "msc"
            | "inf"
    )
}

/// Files the Open button may hand to Windows: documents, pictures, audio, video, data and plain
/// code or text that opens in a viewer or an editor. Anything else (programs, scripts, shortcuts,
/// macro documents, settings files, an unknown type) is not opened: Reveal in folder is offered.
pub fn is_openable(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if ext == name.to_lowercase() || is_runnable(name) {
        return false;
    }
    // Plain text, data, code, pictures (not SVG: it runs script in a browser), audio, video and PDF.
    // Left out on purpose: every Office and OpenDocument type (macros, and a remote template link
    // that signs in to another server when opened), XML (Office opens some of it), and scripts.
    const SAFE: &[&str] = &[
        "txt", "md", "markdown", "rst", "log", "csv", "tsv", "json", "yaml", "yml", "toml", "ini",
        "cfg", "conf", "lock", "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif",
        "tif", "tiff", "mp3", "wav", "ogg", "oga", "m4a", "aac", "flac", "opus", "mp4", "webm",
        "mov", "m4v", "ogv", "mkv", "ts", "tsx", "css", "scss", "rs", "go", "java", "c", "cpp",
        "h", "hpp", "sql", "zip",
    ];
    SAFE.contains(&ext.as_str())
}

/// Media the viewer streams through the asset protocol, by extension.
pub fn served_kind(ext: &str) -> Option<ServedKind> {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif" | "svg" => {
            Some(ServedKind::Image)
        }
        "pdf" => Some(ServedKind::Pdf),
        "mp3" | "wav" | "ogg" | "oga" | "m4a" | "aac" | "flac" | "opus" => Some(ServedKind::Audio),
        "mp4" | "webm" | "mov" | "m4v" | "ogv" | "mkv" => Some(ServedKind::Video),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServedKind {
    Image,
    Pdf,
    Audio,
    Video,
}

/// Does the start of the file look like what its extension says? A `.pdf` that begins with
/// `<html` would otherwise be served as a web page by the asset protocol, which sniffs bytes.
/// `head` is the first bytes of the file (a few hundred are enough).
pub fn sniff_ok(ext: &str, head: &[u8]) -> bool {
    let kind = match served_kind(ext) {
        Some(k) => k,
        None => return false,
    };
    match kind {
        // The asset protocol decides the type from the first bytes, and only a PDF that starts with
        // `%PDF` is treated as one: a file with markup in front of a later `%PDF-` is a web page.
        ServedKind::Pdf => {
            let h = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
            let start = h
                .iter()
                .position(|b| !b.is_ascii_whitespace())
                .unwrap_or(h.len());
            h[start..].starts_with(b"%PDF-") && !looks_like_markup(&h[start..])
        }
        ServedKind::Image => match ext {
            "png" => head.starts_with(b"\x89PNG"),
            "jpg" | "jpeg" => head.starts_with(&[0xFF, 0xD8, 0xFF]),
            "gif" => head.starts_with(b"GIF8"),
            "webp" => head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP",
            "bmp" => head.starts_with(b"BM"),
            "ico" => head.starts_with(&[0, 0, 1, 0]) || head.starts_with(&[0, 0, 2, 0]),
            "avif" => head.len() >= 12 && &head[4..8] == b"ftyp",
            // An SVG is text; it only ever loads in an <img>, where its script does not run.
            "svg" => {
                let t = String::from_utf8_lossy(head).to_lowercase();
                let t = t.trim_start_matches('\u{feff}').trim_start();
                t.starts_with("<svg") || t.starts_with("<?xml") || t.starts_with("<!--")
            }
            _ => false,
        },
        // Audio and video have many container formats: refuse what is plainly a web page or
        // script, which is the case the asset protocol would turn into a document.
        ServedKind::Audio | ServedKind::Video => !looks_like_markup(head),
    }
}

fn looks_like_markup(head: &[u8]) -> bool {
    let t = String::from_utf8_lossy(&head[..head.len().min(512)]).to_lowercase();
    let t = t.trim_start_matches('\u{feff}').trim_start();
    t.starts_with('<') || t.starts_with("<!doctype") || t.starts_with("javascript:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_names_are_found_in_any_folder_and_case() {
        for p in [
            ".env",
            "app/.env.production",
            "A/B/CERT.PEM",
            "id_rsa",
            "x/.git/config",
            "infra/prod.tfvars",
            ".git-credentials",
            ".PGPASS",
            "web/.htpasswd",
            "terraform.tfstate",
        ] {
            assert!(is_secret_path(p), "{p}");
        }
        for p in [".env.example", "id_rsa.pub", "src/env.ts", "README.md"] {
            assert!(!is_secret_path(p), "{p}");
        }
    }

    #[test]
    fn colons_and_trailing_dots_are_odd() {
        assert!(odd_component(".env::$DATA").is_some());
        assert!(odd_component("a/b.pem::$DATA").is_some());
        assert!(odd_component(".git::$INDEX_ALLOCATION/config").is_some());
        assert!(odd_component("name.").is_some());
        assert!(odd_component("a/b/c.txt").is_none());
    }

    #[test]
    fn runnable_files_are_recognised() {
        for n in [
            "setup.EXE",
            "a.msi",
            "x.hta",
            "evil.lnk",
            "run.ps1",
            "a.b.js",
            "n.jar",
        ] {
            assert!(is_runnable(n), "{n}");
        }
        for n in ["notes.txt", "a.ts", "report.pdf", "exe", "README"] {
            assert!(!is_runnable(n), "{n}");
        }
    }

    #[test]
    fn a_pdf_that_is_really_html_is_refused() {
        assert!(sniff_ok("pdf", b"%PDF-1.7\n..."));
        assert!(!sniff_ok("pdf", b"<html><script>alert(1)</script>"));
        assert!(!sniff_ok("pdf", b"<script>fetch('x')</script>"));
        assert!(sniff_ok("png", b"\x89PNG\r\n\x1a\n"));
        assert!(!sniff_ok("png", b"<html>"));
        assert!(sniff_ok(
            "svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"
        ));
        assert!(!sniff_ok("svg", b"<html><svg/></html>"));
        assert!(!sniff_ok("mp4", b"<!DOCTYPE html><title>x</title>"));
        assert!(sniff_ok("mp4", b"\x00\x00\x00\x18ftypmp42"));
        assert!(!sniff_ok("txt", b"hello"));
        // A page with a PDF marker after it is still a page.
        assert!(!sniff_ok(
            "pdf",
            b"<html><script>x</script><!-- %PDF-1.7 -->"
        ));
        assert!(!sniff_ok(
            "pdf",
            b"<?xml version=\"1.0\"?><html><script>x</script></html> %PDF-1.4"
        ));
        assert!(sniff_ok("pdf", b"\xEF\xBB\xBF  \n%PDF-1.4"));
    }

    #[test]
    fn page_named_folders_are_checked_before_the_disk() {
        for bad in [
            "\\\\host\\share",
            "\\\\?\\UNC\\host\\share",
            "\\\\.\\UNC\\host\\share",
            "\\/host/share",
            "/\\host\\share",
            "//host/share",
            "\\\\?\\GLOBALROOT\\Device\\Mup\\host\\share",
            "relative\\dir",
            "C:\\a\\..\\b",
            "",
        ] {
            assert!(pre_check_root(bad).is_err(), "{bad}");
        }
        assert_eq!(
            pre_check_root("C:\\Users\\x\\proj").unwrap(),
            "C:\\Users\\x\\proj"
        );
        assert_eq!(
            pre_check_root("\\\\?\\D:\\dev\\proj").unwrap(),
            "D:\\dev\\proj"
        );
        assert!(post_check_root(Path::new("C:\\Users\\x\\.ssh")).is_err());
        assert!(post_check_root(Path::new("C:\\repo\\.git")).is_err());
        assert!(post_check_root(Path::new("\\\\?\\UNC\\host\\share")).is_err());
        assert!(post_check_root(Path::new("C:\\Users\\x\\OneDrive\\proj")).is_ok());
    }

    #[test]
    fn a_pdf_is_served_as_a_pdf_by_tauri_itself() {
        // The asset protocol picks the type from the bytes. If a newer Tauri decided otherwise, a file
        // `sniff_ok` accepts could be served as a web page again: this fails first.
        for body in [
            &b"%PDF-1.7\n1 0 obj"[..],
            &b"\xEF\xBB\xBF  \n%PDF-1.4 <html><script>x</script>"[..],
        ] {
            assert!(sniff_ok("pdf", body));
            let mime = tauri::utils::mime_type::MimeType::parse(body, "x.pdf");
            assert_eq!(mime, "application/pdf");
        }
    }

    #[test]
    fn open_is_an_allow_list() {
        for n in [
            "notes.txt",
            "a.PDF",
            "pic.png",
            "data.csv",
            "main.rs",
            "x.mp4",
        ] {
            assert!(is_openable(n), "{n}");
        }
        for n in [
            "run.py",
            "run.sh",
            "x.chm",
            "a.xll",
            "m.docm",
            "b.xlsm",
            "p.diagcab",
            "c.rdp",
            "x.library-ms",
            "t.theme",
            "w.website",
            "e.exe",
            "s.js",
            "unknown.xyz",
            "noext",
            "evil.exe::$DATA",
            "d.docx",
            "s.xlsx",
            "p.pptx",
            "o.odt",
            "r.rtf",
            "x.xml",
            "v.svg",
            "j.jsx",
            "l.doc",
            "a.url",
        ] {
            assert!(!is_openable(n), "{n}");
        }
    }

    #[test]
    fn newly_listed_secrets_and_dot_parts() {
        for p in [
            "client_secret_1.json",
            "service-account-prod.json",
            "token.json",
            ".dev.vars",
            ".envrc",
            "k.p8",
            "a.gpg",
            ".kube/config",
            ".docker/config.json",
        ] {
            assert!(is_secret_path(p), "{p}");
        }
        assert!(odd_component("src/./main.rs").is_none());
    }

    #[test]
    fn a_junction_or_short_name_that_reaches_a_secret_is_caught() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/config"), "x").unwrap();
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        std::fs::write(root.join("notes.txt"), "ok").unwrap();
        assert!(check_resolved(&root, &root.join("notes.txt")).is_ok());
        assert!(check_resolved(&root, &root.join(".env")).is_err());
        assert!(check_resolved(&root, &root.join(".git/config")).is_err());
        // A junction named `docs` that points at `.git`: mklink /J needs no admin rights.
        #[cfg(windows)]
        {
            let link = root.join("docs");
            let ok = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(root.join(".git"))
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if ok {
                assert!(check_resolved(&root, &link.join("config")).is_err());
            }
            // The 8.3 short name of `.env`, when the volume makes short names.
            let short = root.join("ENV~1");
            if short.exists() {
                assert!(check_resolved(&root, &short).is_err());
            }
        }
    }
}
