/// GitHub sync for the notes folder.
///
/// `connect` is the one-time setup behind Settings → Connect; `pull` / `push`
/// run on window open / close. Every git call is non-interactive, so a missing
/// credential fails fast with a readable error instead of hanging.
/// No ObjC here: everything is plain Rust and unit-tested against a local bare repo.
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
};

use crate::storage::NoteStore;

/// The last sync problem, shown in Settings. `None` when the last sync worked.
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Serialises pull / push / connect so two git processes never race on index.lock.
static GIT_LOCK: Mutex<()> = Mutex::new(());

const GH_PATHS: [&str; 2] = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"];
const TOKEN_USER: &str = "x-access-token";
pub const TOKEN_PAGE: &str =
    "https://github.com/settings/tokens/new?scopes=repo&description=Todizzy%20sync";

pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().ok().and_then(|g| g.clone())
}

fn record<T>(r: &Result<T, String>) {
    if let Ok(mut g) = LAST_ERROR.lock() {
        *g = r.as_ref().err().map(|e| friendly(e));
    }
}

// ── git plumbing ──────────────────────────────────────────────────────────────

fn git_with_input(dir: &Path, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=15"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=10")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't run git: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| format!("Couldn't run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("git {} failed", args.join(" ")) } else { err })
    }
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_with_input(dir, args, None)
}

fn is_repo(dir: &Path) -> bool {
    dir.join(".git").exists()
}

fn is_auth_error(e: &str) -> bool {
    let e = e.to_lowercase();
    [
        "could not read username",
        "could not read password",
        "authentication failed",
        "terminal prompts disabled",
        "permission denied (publickey)",
        "invalid username or password",
        "repository not found",
        "error: 403",
        "returned error: 403",
    ]
    .iter()
    .any(|p| e.contains(p))
}

/// Turn raw git stderr into one sentence a non-git user can act on.
pub fn friendly(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("xcrun") || l.contains("developer tools") || l.contains("couldn't run git") {
        "Git isn't installed yet. Accept macOS's offer to install the Command Line Tools, then click Connect again.".into()
    } else if l.contains("could not resolve host") || l.contains("network is unreachable") || l.contains("timed out") {
        "Couldn't reach GitHub. Check your internet connection.".into()
    } else if l.contains("repository not found") {
        "GitHub couldn't find that repo for this account. Check the URL, or paste a token that can see it.".into()
    } else if is_auth_error(e) {
        "GitHub needs a token for this repo. Click Get token…, create it, paste it in Token, then click Connect again.".into()
    } else if l.contains("conflict") || l.contains("could not apply") {
        "The same note changed on two Macs. Todizzy kept this Mac's copy; edit and close again to retry.".into()
    } else if l.contains("no tracking information") {
        "Sync isn't fully set up. Open Settings and click Connect.".into()
    } else {
        e.lines().last().unwrap_or(e).trim().to_string()
    }
}

/// Accepts `owner/repo`, `github.com/owner/repo`, an https URL, or an ssh URL.
pub fn normalize_url(input: &str) -> Result<String, String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err("Paste your repo first, like you/notes or https://github.com/you/notes".into());
    }
    if s.contains(char::is_whitespace) {
        return Err("That doesn't look like a repo URL (it has spaces).".into());
    }
    if s.starts_with("https://") || s.starts_with("http://") || s.starts_with("git@") || s.starts_with("ssh://") || s.starts_with('/') {
        return Ok(s.to_string());
    }
    let path = s.strip_prefix("github.com/").unwrap_or(s);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 2 && parts.iter().all(|p| !p.is_empty() && !p.contains(':')) {
        let repo = parts[1].trim_end_matches(".git");
        return Ok(format!("https://github.com/{}/{}.git", parts[0], repo));
    }
    Err("Paste the repo's URL, like https://github.com/you/notes".into())
}

/// Hide any token username we added, so Settings shows the URL the user typed.
pub fn display_url(url: &str) -> String {
    url.replacen(&format!("{TOKEN_USER}@"), "", 1)
}

fn with_token_user(url: &str) -> String {
    match url.strip_prefix("https://github.com/") {
        Some(rest) => format!("https://{TOKEN_USER}@github.com/{rest}"),
        None => url.to_string(),
    }
}

pub fn remote_url(dir: &Path) -> Option<String> {
    if !is_repo(dir) {
        return None;
    }
    git(dir, &["remote", "get-url", "origin"]).ok().filter(|u| !u.is_empty())
}

fn ensure_identity(dir: &Path) {
    if git(dir, &["config", "user.email"]).map_or(true, |v| v.is_empty()) {
        let _ = git(dir, &["config", "user.email", "todizzy@users.noreply.github.com"]);
    }
    if git(dir, &["config", "user.name"]).map_or(true, |v| v.is_empty()) {
        let _ = git(dir, &["config", "user.name", "Todizzy"]);
    }
}

fn try_gh_credentials(dir: &Path) -> bool {
    let Some(gh) = GH_PATHS.iter().find(|p| Path::new(p).exists()) else { return false };
    let logged_in = Command::new(gh)
        .args(["auth", "status", "--hostname", "github.com"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_or(false, |s| s.success());
    if !logged_in {
        return false;
    }
    let key = "credential.https://github.com.helper";
    let _ = git(dir, &["config", "--unset-all", key]);
    let _ = git(dir, &["config", "--add", key, ""]);
    let _ = git(dir, &["config", "--add", key, &format!("!'{gh}' auth git-credential")]);
    true
}

fn store_token(dir: &Path, token: &str) -> Result<(), String> {
    let input = format!("protocol=https\nhost=github.com\nusername={TOKEN_USER}\npassword={token}\n\n");
    git_with_input(dir, &["-c", "credential.helper=osxkeychain", "credential", "approve"], Some(&input))
        .map(|_| ())
}

/// Lists the remote's branches, trying the user's existing credentials, then `gh`, then `token`.
fn reach_remote(dir: &Path, url: &str, token: Option<&str>) -> Result<Vec<String>, String> {
    let ls = || git(dir, &["ls-remote", "--heads", "origin"]);
    let mut result = ls();
    let github_https = url.starts_with("https://github.com/") || url.starts_with(&format!("https://{TOKEN_USER}@github.com/"));
    if let Err(e) = &result {
        if github_https && is_auth_error(e) {
            if let Some(token) = token.filter(|t| !t.trim().is_empty()) {
                store_token(dir, token.trim())?;
                git(dir, &["remote", "set-url", "origin", &with_token_user(&display_url(url))])?;
                result = ls();
            } else if try_gh_credentials(dir) {
                result = ls();
                if result.is_err() {
                    let _ = git(dir, &["config", "--unset-all", "credential.https://github.com.helper"]);
                }
            }
        }
    }
    let out = result?;
    Ok(out
        .lines()
        .filter_map(|l| l.split("refs/heads/").nth(1).map(str::to_string))
        .collect())
}

// ── Public operations ────────────────────────────────────────────────────────

/// One-time setup: turn `notes_dir` into a clone of `url`.
/// An empty remote gets this Mac's notes; a remote with notes wins, and this
/// Mac's non-empty notes are added after them as new pages, so nothing is lost.
pub fn connect(notes_dir: &Path, url: &str, token: Option<&str>) -> Result<String, String> {
    let _lock = GIT_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let r = connect_inner(notes_dir, url, token);
    record(&r);
    r.map_err(|e| friendly(&e))
}

fn connect_inner(dir: &Path, url: &str, token: Option<&str>) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let fresh = !is_repo(dir) || git(dir, &["rev-parse", "--verify", "HEAD"]).is_err();
    if !is_repo(dir) {
        git(dir, &["init", "-b", "main"])?;
    }
    ensure_identity(dir);
    git(dir, &["config", "pull.rebase", "true"])?;
    git(dir, &["config", "rebase.autoStash", "true"])?;
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        fs::write(&ignore, "*.tmp\n.DS_Store\n").map_err(|e| e.to_string())?;
    }
    if git(dir, &["remote", "get-url", "origin"]).is_ok() {
        git(dir, &["remote", "set-url", "origin", url])?;
    } else {
        git(dir, &["remote", "add", "origin", url])?;
    }

    let branches = reach_remote(dir, url, token)?;
    let branch = ["main", "master"]
        .iter()
        .map(|b| b.to_string())
        .find(|b| branches.contains(b))
        .or_else(|| branches.first().cloned());

    let Some(branch) = branch else {
        // Empty remote: this Mac's notes become the first commit.
        git(dir, &["add", "-A"])?;
        let _ = git(dir, &["commit", "-m", "todizzy: first sync"]);
        git(dir, &["branch", "-M", "main"])?;
        git(dir, &["push", "-u", "origin", "main"])?;
        return Ok("Connected. Your notes are on GitHub and sync each time you open and close Todizzy.".into());
    };

    git(dir, &["fetch", "origin", &branch])?;
    let remote_ref = format!("origin/{branch}");

    if !fresh {
        // Reconnecting an existing repo: rebase local work onto the remote.
        git(dir, &["add", "-A"])?;
        let _ = git(dir, &["commit", "-m", "todizzy: sync"]);
        if let Err(e) = git(dir, &["rebase", &remote_ref]) {
            let _ = git(dir, &["rebase", "--abort"]);
            return Err(e);
        }
        git(dir, &["branch", &format!("--set-upstream-to={remote_ref}")])?;
        git(dir, &["push", "origin", &format!("HEAD:{branch}")])?;
        return Ok("Connected. Notes sync each time you open and close Todizzy.".into());
    }

    // Fresh Mac joining existing notes: keep its non-empty notes to re-add after checkout.
    let local_notes: Vec<String> = NoteStore::open(dir.to_path_buf())
        .map(|s| s.note_ids().iter().map(|&id| s.load_note(id)).filter(|t| !t.trim().is_empty()).collect())
        .unwrap_or_default();
    let backup = dir.with_file_name(format!("notes-backup-{}", unix_secs()));
    fs::create_dir_all(&backup).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "index.json" || (name.starts_with("note-") && name.ends_with(".txt")) {
            fs::rename(entry.path(), backup.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    let _ = fs::remove_file(&ignore);
    git(dir, &["checkout", "-B", &branch, "--track", &remote_ref])?;
    if !dir.join(".gitignore").exists() {
        let _ = fs::write(dir.join(".gitignore"), "*.tmp\n.DS_Store\n");
    }

    let mut store = NoteStore::open(dir.to_path_buf()).map_err(|e| e.to_string())?;
    let pulled = store.len();
    for text in &local_notes {
        let id = store.create_note();
        store.save_note(id, text).map_err(|e| e.to_string())?;
    }
    git(dir, &["add", "-A"])?;
    if git(dir, &["commit", "-m", "todizzy: add notes from another Mac"]).is_ok() {
        git(dir, &["push", "origin", &format!("HEAD:{branch}")])?;
    }
    let _ = fs::remove_dir_all(&backup);

    let mut msg = format!("Connected. Pulled {pulled} note page{} from GitHub", if pulled == 1 { "" } else { "s" });
    if !local_notes.is_empty() {
        msg += &format!(" and added this Mac's {} as new pages", local_notes.len());
    }
    Ok(msg + ".")
}

/// Pull on open. Never leaves the repo mid-rebase.
pub fn pull(dir: &Path) {
    let _lock = GIT_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let r = git(dir, &["pull", "--rebase", "--autostash"]);
    if r.is_err() {
        let _ = git(dir, &["rebase", "--abort"]);
    }
    record(&r);
}

/// Commit and push on close; if another Mac pushed first, rebase and retry once.
pub fn push(dir: &Path) {
    let _lock = GIT_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    ensure_identity(dir);
    let _ = git(dir, &["add", "-A"]);
    let _ = git(dir, &["commit", "-m", "todizzy: sync"]);
    let mut r = git(dir, &["push"]);
    if r.is_err() {
        let pulled = git(dir, &["pull", "--rebase", "--autostash"]);
        if pulled.is_err() {
            let _ = git(dir, &["rebase", "--abort"]);
        }
        r = pulled.and_then(|_| git(dir, &["push"]));
    }
    record(&r);
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // Tests share LAST_ERROR, so they run one at a time.
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("todizzy-sync-{}-{}-{name}", std::process::id(), unix_nanos()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn unix_nanos() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    fn bare_remote() -> (PathBuf, String) {
        let root = tmp("remote");
        let bare = root.join("notes.git");
        git(&root, &["init", "--bare", "-b", "main", bare.to_str().unwrap()]).unwrap();
        let url = bare.to_string_lossy().into_owned();
        (root, url)
    }

    fn mac_with_note(text: &str) -> PathBuf {
        let notes = tmp("mac").join("notes");
        let store = NoteStore::open(notes.clone()).unwrap();
        store.save_note(store.id_at(0), text).unwrap();
        notes
    }

    fn notes_in(dir: &Path) -> Vec<String> {
        let s = NoteStore::open(dir.to_path_buf()).unwrap();
        s.note_ids().iter().map(|&id| s.load_note(id)).collect()
    }

    #[test]
    fn normalizes_repo_inputs() {
        assert_eq!(normalize_url("you/notes").unwrap(), "https://github.com/you/notes.git");
        assert_eq!(normalize_url(" github.com/you/notes.git/ ").unwrap(), "https://github.com/you/notes.git");
        assert_eq!(normalize_url("https://github.com/you/notes").unwrap(), "https://github.com/you/notes");
        assert_eq!(normalize_url("git@github.com:you/notes.git").unwrap(), "git@github.com:you/notes.git");
        assert!(normalize_url("").is_err());
        assert!(normalize_url("my notes").is_err());
        assert!(normalize_url("notes").is_err());
    }

    #[test]
    fn token_user_is_hidden_from_display() {
        let u = with_token_user("https://github.com/you/notes.git");
        assert_eq!(u, "https://x-access-token@github.com/you/notes.git");
        assert_eq!(display_url(&u), "https://github.com/you/notes.git");
    }

    #[test]
    fn friendly_errors() {
        assert!(friendly("fatal: could not read Username for 'https://github.com': terminal prompts disabled").contains("token"));
        assert!(friendly("ssh: Could not resolve hostname github.com").contains("internet"));
        assert!(friendly("xcrun: error: invalid active developer path").contains("Command Line Tools"));
    }

    #[test]
    fn first_mac_pushes_then_second_mac_gets_both() {
        let _g = serial();
        let (_root, url) = bare_remote();

        let mac_a = mac_with_note("groceries");
        let msg = connect(&mac_a, &url, None).unwrap();
        assert!(msg.contains("on GitHub"), "{msg}");

        let mac_b = mac_with_note("from b");
        let msg = connect(&mac_b, &url, None).unwrap();
        assert!(msg.contains("Pulled 1 note page") && msg.contains("added this Mac's 1"), "{msg}");
        assert_eq!(notes_in(&mac_b), vec!["groceries", "from b"]);
        let leftovers = fs::read_dir(mac_b.parent().unwrap()).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("notes-backup")).count();
        assert_eq!(leftovers, 0, "backup folder should be removed after a clean connect");

        // B's added page reaches A on the next pull.
        pull(&mac_a);
        assert_eq!(last_error(), None);
        assert_eq!(notes_in(&mac_a), vec!["groceries", "from b"]);
    }

    #[test]
    fn empty_second_mac_just_takes_remote_notes() {
        let _g = serial();
        let (_root, url) = bare_remote();
        connect(&mac_with_note("hello"), &url, None).unwrap();
        let mac_b = mac_with_note("");
        connect(&mac_b, &url, None).unwrap();
        assert_eq!(notes_in(&mac_b), vec!["hello"]);
    }

    #[test]
    fn push_rebases_when_other_mac_pushed_first() {
        let _g = serial();
        let (_root, url) = bare_remote();
        let mac_a = mac_with_note("a1");
        connect(&mac_a, &url, None).unwrap();
        let mac_b = mac_with_note("");
        connect(&mac_b, &url, None).unwrap();

        // Both add a page without pulling: B's push must rebase over A's.
        let mut sa = NoteStore::open(mac_a.clone()).unwrap();
        let ida = sa.create_note();
        sa.save_note(ida, "a2").unwrap();
        push(&mac_a);
        assert_eq!(last_error(), None);

        let sb = NoteStore::open(mac_b.clone()).unwrap();
        sb.save_note(sb.id_at(0), "a1 edited on b").unwrap();
        push(&mac_b);
        assert_eq!(last_error(), None);
        pull(&mac_a);
        assert_eq!(notes_in(&mac_a), vec!["a1 edited on b", "a2"]);
    }

    #[test]
    fn unreachable_remote_reports_error() {
        let _g = serial();
        let mac = mac_with_note("x");
        let err = connect(&mac, "/nonexistent/todizzy/notes.git", None).unwrap_err();
        assert!(!err.is_empty());
        assert!(last_error().is_some());
    }
}
