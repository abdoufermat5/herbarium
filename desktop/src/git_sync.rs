// 1-Click Git Sync for the open Herbarium vault using the system `git` binary.
// Always sets `GIT_TERMINAL_PROMPT=0` so git never hangs waiting for interactive
// credentials in a desktop process.

use std::path::Path;
use std::process::Command;

use serde::Serialize;

const GITIGNORE_ENTRIES: [&str; 4] = [
    ".herbarium/index.sqlite*",
    ".herbarium/cache/",
    ".herbarium/previews/",
    "*.lock",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncStatus {
    pub available: bool,
    pub initialized: bool,
    pub branch: Option<String>,
    pub remote: Option<String>,
    pub dirty_count: usize,
    pub ahead: usize,
    pub behind: usize,
    pub last_commit: Option<String>,
    pub summary: Option<String>,
}

struct CmdOutput {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn run_git(vault_dir: &Path, args: &[&str]) -> Result<CmdOutput, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(vault_dir)
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    Ok(CmdOutput {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

fn git_available() -> bool {
    let mut cmd = Command::new("git");
    cmd.arg("--version").env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().is_ok_and(|o| o.status.success())
}

fn error_text(out: &CmdOutput, fallback: &str) -> String {
    let err = out.stderr.trim();
    if !err.is_empty() {
        return err.to_string();
    }
    let msg = out.stdout.trim();
    if !msg.is_empty() {
        return msg.to_string();
    }
    fallback.to_string()
}

fn parse_ahead_behind(raw: &str) -> (usize, usize) {
    // `git rev-list --left-right --count @{u}...HEAD` emits `<behind>\t<ahead>`.
    let mut parts = raw.split_whitespace();
    let behind = parts
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let ahead = parts
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    (ahead, behind)
}

fn merge_gitignore(existing: &str) -> String {
    let present: Vec<&str> = existing.lines().map(str::trim).collect();
    let missing: Vec<&str> = GITIGNORE_ENTRIES
        .iter()
        .copied()
        .filter(|entry| !present.contains(entry))
        .collect();
    if missing.is_empty() {
        return existing.to_string();
    }
    let mut out = existing.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str("# Herbarium local cache & index\n");
    for entry in missing {
        out.push_str(entry);
        out.push('\n');
    }
    out
}

fn ensure_gitignore(vault_dir: &Path) -> Result<(), String> {
    let path = vault_dir.join(".gitignore");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let updated = merge_gitignore(&existing);
    if updated != existing || !path.exists() {
        herbarium_core::vault::write_atomic(&path, updated.as_bytes())?;
    }
    Ok(())
}

fn current_branch(vault_dir: &Path) -> Option<String> {
    if let Ok(out) = run_git(vault_dir, &["symbolic-ref", "--short", "HEAD"])
        && out.ok
    {
        let b = out.stdout.trim();
        if !b.is_empty() {
            return Some(b.to_string());
        }
    }
    if let Ok(out) = run_git(vault_dir, &["rev-parse", "--short", "HEAD"])
        && out.ok
    {
        let b = out.stdout.trim();
        if !b.is_empty() {
            return Some(b.to_string());
        }
    }
    None
}

fn origin_remote(vault_dir: &Path) -> Option<String> {
    let out = run_git(vault_dir, &["remote", "get-url", "origin"]).ok()?;
    if !out.ok {
        return None;
    }
    let url = out.stdout.trim();
    (!url.is_empty()).then(|| url.to_string())
}

fn set_origin_remote(vault_dir: &Path, url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        if origin_remote(vault_dir).is_some() {
            let out = run_git(vault_dir, &["remote", "remove", "origin"])?;
            if !out.ok {
                return Err(error_text(&out, "could not remove origin remote"));
            }
        }
        return Ok(());
    }
    let args = if origin_remote(vault_dir).is_some() {
        ["remote", "set-url", "origin", trimmed]
    } else {
        ["remote", "add", "origin", trimmed]
    };
    let out = run_git(vault_dir, &args)?;
    if !out.ok {
        return Err(error_text(&out, "could not configure origin remote"));
    }
    Ok(())
}

pub fn status(vault_dir: &Path) -> GitSyncStatus {
    if !git_available() {
        return GitSyncStatus {
            available: false,
            initialized: false,
            branch: None,
            remote: None,
            dirty_count: 0,
            ahead: 0,
            behind: 0,
            last_commit: None,
            summary: None,
        };
    }

    let initialized = run_git(vault_dir, &["rev-parse", "--is-inside-work-tree"])
        .is_ok_and(|out| out.ok && out.stdout.trim() == "true");

    if !initialized {
        return GitSyncStatus {
            available: true,
            initialized: false,
            branch: None,
            remote: None,
            dirty_count: 0,
            ahead: 0,
            behind: 0,
            last_commit: None,
            summary: None,
        };
    }

    let branch = current_branch(vault_dir);
    let remote = origin_remote(vault_dir);

    let dirty_count = run_git(vault_dir, &["status", "--porcelain"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);

    let (ahead, behind) = run_git(
        vault_dir,
        &["rev-list", "--left-right", "--count", "@{u}...HEAD"],
    )
    .ok()
    .filter(|o| o.ok)
    .map(|o| parse_ahead_behind(&o.stdout))
    .unwrap_or((0, 0));

    let last_commit = run_git(vault_dir, &["log", "-1", "--format=%ar · %s"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.trim().to_string())
        .filter(|s| !s.is_empty());

    GitSyncStatus {
        available: true,
        initialized: true,
        branch,
        remote,
        dirty_count,
        ahead,
        behind,
        last_commit,
        summary: None,
    }
}

pub fn init(vault_dir: &Path, remote_url: Option<&str>) -> Result<GitSyncStatus, String> {
    if !git_available() {
        return Err("git is not installed or not on PATH".into());
    }

    let already = run_git(vault_dir, &["rev-parse", "--is-inside-work-tree"])
        .is_ok_and(|out| out.ok && out.stdout.trim() == "true");
    if !already {
        let init_main = run_git(vault_dir, &["init", "-b", "main"])?;
        if !init_main.ok {
            let fallback = run_git(vault_dir, &["init"])?;
            if !fallback.ok {
                return Err(error_text(&fallback, "could not initialize git repository"));
            }
        }
    }

    ensure_gitignore(vault_dir)?;

    let has_remote = remote_url.is_some_and(|u| !u.trim().is_empty());
    if let Some(url) = remote_url
        && !url.trim().is_empty()
    {
        set_origin_remote(vault_dir, url)?;
    }

    let mut st = status(vault_dir);
    st.summary = Some(if has_remote {
        "Initialized git repository with origin remote".into()
    } else {
        "Initialized git repository".into()
    });
    Ok(st)
}

pub fn set_remote(vault_dir: &Path, remote_url: &str) -> Result<GitSyncStatus, String> {
    let cur = status(vault_dir);
    if !cur.available {
        return Err("git is not installed or not on PATH".into());
    }
    if !cur.initialized {
        return Err("vault is not a git repository; initialize git sync first".into());
    }

    set_origin_remote(vault_dir, remote_url)?;
    let mut st = status(vault_dir);
    st.summary = Some(if remote_url.trim().is_empty() {
        "Removed origin remote".into()
    } else {
        "Updated origin remote".into()
    });
    Ok(st)
}

pub fn sync_now(vault_dir: &Path, message: Option<&str>) -> Result<GitSyncStatus, String> {
    let cur = status(vault_dir);
    if !cur.available {
        return Err("git is not installed or not on PATH".into());
    }
    if !cur.initialized {
        return Err("vault is not a git repository; initialize git sync first".into());
    }

    let add = run_git(vault_dir, &["add", "-A"])?;
    if !add.ok {
        return Err(error_text(&add, "git add failed"));
    }

    let porcelain = run_git(vault_dir, &["status", "--porcelain"])?;
    if !porcelain.ok {
        return Err(error_text(&porcelain, "git status failed"));
    }

    let mut committed = false;
    if porcelain.stdout.lines().any(|l| !l.trim().is_empty()) {
        let msg = message
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or("Herbarium vault sync");
        let commit = run_git(vault_dir, &["commit", "-m", msg])?;
        if !commit.ok {
            return Err(error_text(&commit, "git commit failed"));
        }
        committed = true;
    }

    let branch = current_branch(vault_dir).unwrap_or_else(|| "main".into());
    let has_origin = origin_remote(vault_dir).is_some();

    if has_origin {
        let pull = run_git(
            vault_dir,
            &["pull", "--rebase", "--autostash", "origin", &branch],
        )?;
        if !pull.ok {
            let lower = pull.stderr.to_ascii_lowercase();
            let empty_remote_ref = lower.contains("couldn't find remote ref")
                || lower.contains("could not find remote ref")
                || lower.contains("no such ref");
            if !empty_remote_ref {
                return Err(error_text(&pull, "git pull failed"));
            }
        }

        let push = run_git(vault_dir, &["push", "-u", "origin", &branch])?;
        if !push.ok {
            return Err(error_text(&push, "git push failed"));
        }

        let mut st = status(vault_dir);
        st.summary = Some(format!("Synced to origin/{branch}"));
        Ok(st)
    } else {
        let mut st = status(vault_dir);
        st.summary = Some(if committed {
            "Committed locally (no remote configured)".into()
        } else {
            "Already up to date (no remote configured)".into()
        });
        Ok(st)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ahead_and_behind_from_rev_list() {
        assert_eq!(parse_ahead_behind("2\t5\n"), (5, 2));
        assert_eq!(parse_ahead_behind("0\t0"), (0, 0));
        assert_eq!(parse_ahead_behind(""), (0, 0));
    }

    #[test]
    fn merges_gitignore_entries_idempotently() {
        let first = merge_gitignore("");
        for entry in GITIGNORE_ENTRIES {
            assert!(first.contains(entry), "missing {entry}");
        }
        let second = merge_gitignore(&first);
        assert_eq!(first, second);

        let partial = merge_gitignore("node_modules/\n*.lock\n");
        assert!(partial.starts_with("node_modules/\n*.lock\n"));
        assert!(partial.contains(".herbarium/index.sqlite*"));
        assert_eq!(partial.matches("*.lock").count(), 1);
    }
}
