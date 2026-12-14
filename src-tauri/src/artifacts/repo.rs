//! The folder's GitHub page (T-089): the chat box's folder menu shows "Open repository on GitHub"
//! only when the folder's `origin` points at github.com. Only an https://github.com/<owner>/<repo>
//! address is ever built, whatever the remote says, so a hostile remote cannot make the hub open
//! another site or a program.

use std::path::Path;

/// Turns a git remote into the repository's web address, or None when it is not on github.com.
pub fn github_url(remote: &str) -> Option<String> {
    let r = remote.trim();
    let path = r
        .strip_prefix("https://github.com/")
        .or_else(|| r.strip_prefix("http://github.com/"))
        .or_else(|| r.strip_prefix("ssh://git@github.com/"))
        .or_else(|| r.strip_prefix("git@github.com:"))?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let ok = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (ok(owner) && ok(repo)).then(|| format!("https://github.com/{owner}/{repo}"))
}

fn origin(root: &Path) -> Option<String> {
    let out = super::run_git_ok(root, ["remote", "get-url", "origin"]).ok()?;
    github_url(out.lines().next()?)
}

/// The GitHub page of the folder's repository, or None.
#[tauri::command(async)]
pub fn artifact_repo_url(root: String) -> Result<Option<String>, String> {
    Ok(origin(&super::resolve_root(&root)?))
}

/// Opens the folder's GitHub page in the default browser.
#[tauri::command(async)]
pub fn artifact_open_repo(app: tauri::AppHandle, root: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = origin(&super::resolve_root(&root)?)
        .ok_or_else(|| "This folder has no GitHub repository.".to_string())?;
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| format!("Windows couldn't open the page: {e}"))
}

#[cfg(test)]
mod tests {
    use super::github_url;

    #[test]
    fn github_remotes_become_web_addresses() {
        let want = Some("https://github.com/acme/invoice-api".to_string());
        for r in [
            "https://github.com/acme/invoice-api.git",
            "https://github.com/acme/invoice-api",
            "https://github.com/acme/invoice-api/",
            "git@github.com:acme/invoice-api.git",
            "ssh://git@github.com/acme/invoice-api.git",
            "  https://github.com/acme/invoice-api.git\n",
        ] {
            assert_eq!(github_url(r), want, "{r}");
        }
    }

    #[test]
    fn other_hosts_and_odd_remotes_are_refused() {
        for r in [
            "https://gitlab.com/acme/invoice-api.git",
            "https://github.com.evil.example/acme/x.git",
            "https://github.com/acme/x/../../y",
            "https://github.com/acme",
            "https://github.com/acme/x/extra",
            "https://github.com/acme/x y",
            "https://github.com/../x",
            "file:///C:/repo",
            "C:\\repo",
            "",
        ] {
            assert_eq!(github_url(r), None, "{r}");
        }
    }
}
