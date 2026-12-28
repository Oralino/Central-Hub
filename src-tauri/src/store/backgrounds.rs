//! Custom theme background files (T-030). The owner picks a file; `import_theme_background`
//! copies it into `<app data>/backgrounds/<random 16 hex>.<ext>` after checking its type and
//! size, and the original path is never kept. The webview reads the copy through the asset
//! protocol, which tauri.conf.json scopes to that folder only. Every file name that crosses
//! the IPC boundary is checked by `kind_of_background_name` (exactly 16 lowercase hex digits
//! plus an allowed extension), so no path separators, `..`, reserved Windows names or other
//! extensions can get through. Imports also check the file's first bytes (`looks_like`). Files no saved theme uses are removed on save.

use std::collections::HashSet;
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::StoreState;
use super::model::{AppSettings, BackgroundKind};

pub const BACKGROUNDS_DIR: &str = "backgrounds";
/// Largest background file the hub will copy.
pub const MAX_BACKGROUND_BYTES: u64 = 200 * 1024 * 1024;
/// Unreferenced files younger than this survive cleanup, so a file imported a moment ago
/// (not yet saved into a theme) isn't deleted by an unrelated settings save.
const CLEANUP_GRACE: Duration = Duration::from_secs(600);

const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const VIDEO_EXTS: [&str; 2] = ["mp4", "webm"];

/// Result of an import: the new file name and its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedBackground {
    pub file: String,
    pub kind: BackgroundKind,
}

fn kind_of_ext(ext: &str) -> Option<BackgroundKind> {
    if IMAGE_EXTS.contains(&ext) {
        Some(BackgroundKind::Image)
    } else if VIDEO_EXTS.contains(&ext) {
        Some(BackgroundKind::Video)
    } else {
        None
    }
}

/// Returns the kind for a name of exactly the shape the importer creates (16 lowercase hex
/// digits, an allowed extension), else `None`. Used by settings validation and every
/// command that takes a file name from the UI.
pub fn kind_of_background_name(name: &str) -> Option<BackgroundKind> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty()
        || stem.len() != 16
        || !stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    kind_of_ext(ext)
}

/// Cheap magic-byte check so a renamed non-media file is refused.
fn looks_like(ext: &str, head: &[u8]) -> bool {
    match ext {
        "png" => head.starts_with(&[0x89, b'P', b'N', b'G']),
        "jpg" | "jpeg" => head.starts_with(&[0xFF, 0xD8, 0xFF]),
        "gif" => head.starts_with(b"GIF8"),
        "webp" => head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP",
        "mp4" => head.len() >= 8 && &head[4..8] == b"ftyp",
        "webm" => head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]),
        _ => false,
    }
}

/// 16 random hex digits from std's randomly seeded hasher plus time, pid and a counter.
fn random_hex16() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.write_u32(std::process::id());
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    format!("{:016x}", h.finish())
}

/// Copies `source` into `dir` as `<random>.<ext>` (temp name, then rename). The source must
/// be a regular file with an allowed extension and at most `max_bytes`.
pub fn import_into(
    dir: &Path,
    source: &Path,
    max_bytes: u64,
) -> Result<ImportedBackground, String> {
    let source = source
        .canonicalize()
        .map_err(|_| "Couldn't open that file.".to_string())?;
    let meta = fs::metadata(&source).map_err(|_| "Couldn't read that file.".to_string())?;
    if !meta.is_file() {
        return Err("Choose a picture or video file.".into());
    }
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or("Choose a PNG, JPG, WebP, GIF, MP4 or WebM file.")?;
    let kind = kind_of_ext(&ext).ok_or("Choose a PNG, JPG, WebP, GIF, MP4 or WebM file.")?;
    if meta.len() > max_bytes {
        return Err(format!(
            "That file is larger than {} MB.",
            max_bytes / (1024 * 1024)
        ));
    }
    let mut head = [0u8; 12];
    let n = fs::File::open(&source)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .map_err(|_| "Couldn't read that file.".to_string())?;
    if !looks_like(&ext, &head[..n]) {
        return Err(format!("That file isn't a real .{ext} file."));
    }
    fs::create_dir_all(dir).map_err(|e| format!("Couldn't create the backgrounds folder: {e}."))?;
    let name = format!("{}.{ext}", random_hex16());
    let tmp = dir.join(format!("{name}.part"));
    let dest = dir.join(&name);
    // fs::copy keeps the source's modified time on Windows, so stamp the copy as new: the
    // cleanup grace period must count from the import, not from the photo's age.
    let copied = fs::copy(&source, &tmp)
        .and_then(|_| {
            fs::OpenOptions::new()
                .write(true)
                .open(&tmp)?
                .set_modified(SystemTime::now())
        })
        .and_then(|_| fs::rename(&tmp, &dest));
    if let Err(e) = copied {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Couldn't copy the file: {e}."));
    }
    Ok(ImportedBackground { file: name, kind })
}

/// Absolute path of a background inside `dir`, for a validated name.
pub fn path_in(dir: &Path, file: &str) -> Result<PathBuf, String> {
    if kind_of_background_name(file).is_none() {
        return Err("That isn't a background file name.".into());
    }
    Ok(dir.join(file))
}

/// File names in `dir` that match the pattern and are not in `referenced`.
pub fn unreferenced_files(dir: &Path, referenced: &HashSet<String>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| kind_of_background_name(n).is_some() && !referenced.contains(n))
        .collect()
}

/// File names that saved themes use.
pub fn referenced_files(settings: &AppSettings) -> HashSet<String> {
    settings
        .custom_themes
        .iter()
        .filter_map(|t| t.background.as_ref().map(|b| b.file.clone()))
        .collect()
}

/// Removes unreferenced background files older than `min_age`; returns how many.
pub fn cleanup(dir: &Path, referenced: &HashSet<String>, min_age: Duration) -> usize {
    let mut removed = 0;
    for name in unreferenced_files(dir, referenced) {
        let path = dir.join(&name);
        // Age counts from the later of created and modified (created may be unavailable).
        let old_enough = fs::metadata(&path)
            .ok()
            .and_then(|m| {
                let modified = m.modified().ok()?;
                Some(m.created().map_or(modified, |c| c.max(modified)))
            })
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Cleanup with the production grace period; called by `StoreState::save_settings`.
pub fn cleanup_unreferenced(dir: &Path, settings: &AppSettings, also_keep: HashSet<String>) {
    let mut referenced = referenced_files(settings);
    referenced.extend(also_keep);
    cleanup(dir, &referenced, CLEANUP_GRACE);
}

/// Deletes one background unless a saved theme still uses it. Inner part of
/// `delete_theme_background`.
pub fn delete_in(dir: &Path, file: &str, settings: &AppSettings) -> Result<(), String> {
    let path = path_in(dir, file)?;
    if referenced_files(settings).contains(file) {
        return Err("A saved theme still uses that background.".into());
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Couldn't delete the file: {e}.")),
    }
}

/// Copies a picked file into the hub's backgrounds folder (see the module comment). Called
/// by the Appearance editor after the file dialog; the source path is not kept.
#[tauri::command]
pub fn import_theme_background(
    state: tauri::State<'_, StoreState>,
    path: String,
) -> Result<ImportedBackground, String> {
    let dir = state.backgrounds_dir();
    import_into(&dir, Path::new(&path), MAX_BACKGROUND_BYTES)
}

/// Deletes an imported background that no saved theme uses (an abandoned pick).
#[tauri::command]
pub fn delete_theme_background(
    state: tauri::State<'_, StoreState>,
    file: String,
) -> Result<(), String> {
    delete_in(&state.backgrounds_dir(), &file, &state.get_settings())
}

/// Absolute path of a background, for `convertFileSrc` in the UI.
#[tauri::command]
pub fn theme_background_path(
    state: tauri::State<'_, StoreState>,
    file: String,
) -> Result<String, String> {
    path_in(&state.backgrounds_dir(), &file).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn name_pattern_accepts_only_importer_names() {
        assert_eq!(
            kind_of_background_name("0123456789abcdef.png"),
            Some(BackgroundKind::Image)
        );
        assert_eq!(
            kind_of_background_name("0123456789abcdef.webm"),
            Some(BackgroundKind::Video)
        );
        for bad in [
            "",
            ".png",
            "a.exe",
            "a.PNG",
            "A.png",
            "../a.png",
            "a/b.png",
            "a\\b.png",
            "a..png",
            "a.png.exe",
            "a b.png",
            "C:a.png",
            "a.png ",
            "a",
            "con.png",
            "ab-12.webm",
            "0123456789ABCDEF.png",
            "0123456789abcde.png",
            "0123456789abcdef0.png",
        ] {
            assert_eq!(kind_of_background_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn import_copies_with_random_name_and_keeps_source() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        let p = write(src.path(), "My Photo.JPG", b"\xFF\xD8\xFFdata");
        let got = import_into(&dst.path().join("backgrounds"), &p, 1000).unwrap();
        assert_eq!(got.kind, BackgroundKind::Image);
        assert!(got.file.ends_with(".jpg"));
        assert!(kind_of_background_name(&got.file).is_some());
        let copy = dst.path().join("backgrounds").join(&got.file);
        assert_eq!(fs::read(copy).unwrap(), b"\xFF\xD8\xFFdata");
        assert!(p.exists());
        let leftovers = fs::read_dir(dst.path().join("backgrounds"))
            .unwrap()
            .count();
        assert_eq!(leftovers, 1, "no temp file left behind");
        let other = import_into(dst.path(), &p, 1000).unwrap();
        assert_ne!(other.file, got.file);
    }

    #[test]
    fn import_refuses_renamed_non_media_and_old_photos_survive_cleanup() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        let fake = write(src.path(), "a.png", b"not a png at all");
        assert!(import_into(dst.path(), &fake, 1000).is_err());
        let real = write(src.path(), "old.png", b"\x89PNG\r\n\x1a\nrest");
        let year_ago = SystemTime::now() - Duration::from_secs(365 * 86_400);
        fs::File::options()
            .write(true)
            .open(&real)
            .unwrap()
            .set_modified(year_ago)
            .unwrap();
        let got = import_into(dst.path(), &real, 1000).unwrap();
        assert_eq!(cleanup(dst.path(), &HashSet::new(), CLEANUP_GRACE), 0);
        assert!(dst.path().join(got.file).exists());
    }

    #[test]
    fn import_refuses_bad_extension_directory_missing_and_large() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        let exe = write(src.path(), "a.exe", b"x");
        assert!(import_into(dst.path(), &exe, 1000).is_err());
        let none = write(src.path(), "noext", b"x");
        assert!(import_into(dst.path(), &none, 1000).is_err());
        assert!(import_into(dst.path(), src.path(), 1000).is_err());
        assert!(import_into(dst.path(), &src.path().join("missing.png"), 1000).is_err());
        let big = write(src.path(), "big.mp4", b"\0\0\0\x18ftypmp42\0\0\0\0\0\0\0\0");
        assert!(import_into(dst.path(), &big, 10).is_err());
        assert!(import_into(dst.path(), &big, 20).is_ok());
    }

    #[test]
    fn path_and_delete_refuse_traversal_and_used_files() {
        let dir = TempDir::new().unwrap();
        assert!(path_in(dir.path(), "../x.png").is_err());
        assert!(path_in(dir.path(), "a/b.png").is_err());
        assert!(path_in(dir.path(), "0000000000000004.png").is_ok());
        let outside = TempDir::new().unwrap();
        let victim = write(outside.path(), "keep.png", b"x");
        let rel = format!("..{}keep.png", std::path::MAIN_SEPARATOR);
        assert!(delete_in(dir.path(), &rel, &AppSettings::default()).is_err());
        assert!(victim.exists());

        write(dir.path(), "0000000000000001.png", b"x");
        write(dir.path(), "0000000000000002.png", b"x");
        let mut s = AppSettings::default();
        s.custom_themes.push(crate::store::model::CustomTheme {
            id: "t".into(),
            name: "T".into(),
            base: crate::store::ThemeMode::Dark,
            background: Some(crate::store::model::ThemeBackground {
                file: "0000000000000001.png".into(),
                kind: BackgroundKind::Image,
            }),
            dim: 0,
            blur: 0,
            offset_x: 0,
            offset_y: 0,
            zoom: 100,
            sidebar_opacity: 0,
            chat_opacity: 100,
            panel_opacity: 100,
            areas: Default::default(),
        });
        assert!(delete_in(dir.path(), "0000000000000001.png", &s).is_err());
        assert!(dir.path().join("0000000000000001.png").exists());
        delete_in(dir.path(), "0000000000000002.png", &s).unwrap();
        assert!(!dir.path().join("0000000000000002.png").exists());
    }

    #[test]
    fn cleanup_only_touches_matching_unreferenced_files() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "0000000000000001.png", b"x");
        write(dir.path(), "0000000000000003.gif", b"x");
        write(dir.path(), "notes.txt", b"x");
        write(dir.path(), "Weird.PNG", b"x");
        fs::create_dir(dir.path().join("sub.png")).unwrap();
        let refs: HashSet<String> = ["0000000000000001.png".to_string()].into();
        assert_eq!(
            unreferenced_files(dir.path(), &refs),
            vec!["0000000000000003.gif"]
        );
        // A fresh file survives the grace period.
        assert_eq!(cleanup(dir.path(), &refs, Duration::from_secs(3600)), 0);
        assert_eq!(cleanup(dir.path(), &refs, Duration::ZERO), 1);
        assert!(dir.path().join("0000000000000001.png").exists());
        assert!(!dir.path().join("0000000000000003.gif").exists());
        assert!(dir.path().join("notes.txt").exists());
        assert!(dir.path().join("Weird.PNG").exists());
        assert!(dir.path().join("sub.png").is_dir());
        assert_eq!(cleanup(dir.path(), &refs, Duration::ZERO), 0);
        assert!(unreferenced_files(&dir.path().join("none"), &refs).is_empty());
    }
}
