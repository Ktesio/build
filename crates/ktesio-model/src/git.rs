//! Every git ktb reads from goes through here: a git that fails, is
//! missing or refuses the checkout is a [`GitError`] with git's own first
//! line, never an empty answer. A caller that can do without says so with
//! `.ok()`. A git that hangs is stopped at a time limit, so it costs an MCP
//! server one call, not the session. Git writes of `verify` (staging, the
//! commit) have their own runner, with a lock wait and the commit's limit.

use std::fmt;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::signal;

/// Seconds one read-only git call may take, over [`LIMIT`].
const LIMIT_ENV: &str = "KTESIO_GIT_TIMEOUT_S";

/// The time limit of a read: long enough for a `git status` of a huge
/// checkout on a cold disk, and under the 60 s Codex gives a tool call.
const LIMIT: Duration = Duration::from_secs(45);

/// After SIGTERM, on which git removes its `index.lock`, and after SIGKILL;
/// and what a failed git's words may take to arrive.
const GRACE: Duration = Duration::from_secs(2);

/// Why git gave no answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GitFault {
    /// No git on PATH.
    Missing,
    /// The checkout belongs to another user: git refuses to read it.
    Owner,
    /// macOS: `/usr/bin/git` has no developer tools behind it.
    DevTools,
    /// No git repo at or above the folder.
    NoRepo,
    /// Git ran past the time limit and was stopped.
    TimedOut,
    /// Git ran and said no, for a reason of its own.
    Other,
}

/// A git that gave no answer: what failed, in git's words, and the fix.
#[derive(Clone, Debug)]
pub struct GitError {
    pub fault: GitFault,
    /// Git's exit code; none when it did not start or a signal ended it.
    pub code: Option<i32>,
    /// The first line git wrote to stderr that says why, without control
    /// characters; empty when it said nothing.
    pub line: String,
    /// The subcommand that failed.
    pub cmd: String,
    /// What to run, when ktb knows.
    pub fix: Option<String>,
}

impl GitError {
    /// Git ran, and its exit 1 with no more to say means "there is none"
    /// (`rev-parse -q --verify`, `grep`). The developer tools shim exits 1
    /// too, and is no answer.
    pub fn none(&self) -> bool {
        self.code == Some(1) && self.fault == GitFault::Other
    }

    /// Git itself works here and said no to this one call, as it does to
    /// a commit or a path it doesn't know.
    pub fn said_no(&self) -> bool {
        self.code.is_some() && self.fault == GitFault::Other
    }

    fn start(args: &[&str], e: &std::io::Error) -> GitError {
        let missing = e.kind() == std::io::ErrorKind::NotFound;
        GitError {
            fault: if missing {
                GitFault::Missing
            } else {
                GitFault::Other
            },
            code: None,
            line: if missing {
                "git is not on PATH".into()
            } else {
                format!("git did not start: {e}")
            },
            cmd: git_cmd(args).into(),
            fix: missing.then(|| "install git, or put it on the PATH ktb runs with".into()),
        }
    }

    /// `set` is what [`LIMIT_ENV`] holds: a value that gives no limit was
    /// not used, and the error says so rather than ask for it again.
    fn timed_out(cmd: &str, limit: Duration, set: Option<&str>) -> GitError {
        let more = match set.filter(|s| seconds(s).is_none()) {
            Some(s) => format!("{LIMIT_ENV}={s:?} was not used, as it takes seconds above 0"),
            None => format!("{LIMIT_ENV} gives a slow repo more seconds"),
        };
        GitError {
            fault: GitFault::TimedOut,
            code: None,
            line: format!("no answer in {} s, so it was stopped", limit.as_secs()),
            cmd: cmd.into(),
            fix: Some(format!(
                "a `core.fsmonitor` hook or a network mount may hang: see that `git status` ends; {more}"
            )),
        }
    }

    /// The one classifier. Git's messages follow the user's locale, so it
    /// goes by words no translation changes: the `safe.directory` command
    /// git prints, and the names of Apple's tools. A refused checkout never
    /// exits 1, and git also warns of a `safe.directory` entry it skips.
    fn of(root: &Path, args: &[&str], out: &Output) -> GitError {
        let err = String::from_utf8_lossy(&out.stderr);
        let refused = out.status.code() != Some(1);
        let allow = err
            .lines()
            .find(|l| l.trim().starts_with("git config ") && l.contains("safe.directory"));
        let (fault, fix) = if let Some(l) = allow.filter(|_| refused) {
            (
                GitFault::Owner,
                Some(format!("if you trust this checkout, run `{}`", plain(l))),
            )
        } else if refused && err.contains("dubious ownership") {
            (
                GitFault::Owner,
                Some(format!(
                    "if you trust this checkout, run `git config --global --add safe.directory '{}'`",
                    root.display()
                )),
            )
        } else if err.contains("xcrun: error") || err.contains("xcode-select: ") {
            (
                GitFault::DevTools,
                Some("run `xcode-select --install`".into()),
            )
        } else if !in_git(root) {
            (GitFault::NoRepo, None)
        } else {
            (GitFault::Other, None)
        };
        // A warning (an unreadable config) may come before what stopped git.
        let said = || err.lines().map(plain).filter(|l| !l.is_empty());
        GitError {
            fault,
            code: out.status.code(),
            line: said()
                .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                .or_else(|| said().next())
                .unwrap_or_default(),
            cmd: git_cmd(args).into(),
            fix,
        }
    }
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "git {} failed", self.cmd)?;
        match (self.line.as_str(), self.code) {
            ("", Some(c)) => write!(f, " (exit {c})")?,
            ("", None) => write!(f, " (ended by a signal)")?,
            (l, _) => write!(f, ": {l}")?,
        }
        match &self.fix {
            Some(x) => write!(f, "; {x}"),
            None => Ok(()),
        }
    }
}

impl From<GitError> for crate::Error {
    fn from(e: GitError) -> Self {
        crate::Error::env(e.to_string())
    }
}

/// `l` trimmed, without control characters.
fn plain(l: &str) -> String {
    l.trim().chars().filter(|c| !c.is_control()).collect()
}

/// The subcommand `args` run, past any option of git's own.
pub fn git_cmd<'a>(args: &[&'a str]) -> &'a str {
    let mut at = 0;
    while let Some(a) = args.get(at).filter(|a| a.starts_with('-')) {
        at += if *a == "-c" { 2 } else { 1 };
    }
    args.get(at).copied().unwrap_or_default()
}

/// Whether `root` is in a git checkout: a `.git` at or above it, or a
/// `GIT_DIR`. Without one there is nothing for git to say; with one, a git
/// that fails is a fault. An empty `.git` folder is no repo, to git too.
pub fn in_git(root: &Path) -> bool {
    std::env::var_os("GIT_DIR").is_some()
        || root.ancestors().any(|d| {
            let dot = d.join(".git");
            dot.symlink_metadata().is_ok()
                && std::fs::read_dir(&dot).map_or(true, |mut e| e.next().is_some())
        })
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(root).args(args).stdin(Stdio::null());
    c
}

/// Whether a commit gets its own process group, so that stopping it stops
/// the hooks it runs. Not with a terminal, where Ctrl-C must reach it.
pub fn own_group() -> bool {
    !(std::io::stdin().is_terminal() || std::io::stderr().is_terminal())
}

/// The time limit `s` gives, when it is seconds above 0.
fn seconds(s: &str) -> Option<Duration> {
    let n = s.trim().parse().ok().filter(|n| *n > 0)?;
    Some(Duration::from_secs(n))
}

/// A read-only git that was started; [`GitRead::output`] waits for it.
pub struct GitRead {
    root: PathBuf,
    cmd: String,
    /// It may hold `index.lock`.
    locks: bool,
    pid: i32,
    out: Receiver<std::io::Result<Output>>,
    start: Instant,
}

/// Whether this read takes `index.lock`, to save fresh file times: only
/// `status` does, unless told not to. The lock met after any other is
/// somebody else's.
fn takes_lock(args: &[&str]) -> bool {
    git_cmd(args) == "status" && !args.contains(&"--no-optional-locks")
}

/// Whether the repo at `root` is a partial clone: git fetches a file it
/// lacks when a read wants it, so such a read can fail with nothing wrong
/// here but the way to the remote.
pub fn partial_clone(root: &Path) -> bool {
    let key = r"^(extensions\.partialclone|remote\..*\.promisor)$";
    git(root, &["config", "--get-regexp", key]).is_ok()
}

/// Start a read-only git in `root`, for a caller with other work to do
/// meanwhile. One left unread ends by itself. It stays in ktb's process
/// group, so what ends ktb's group (Ctrl-C, a host that cancels) ends it
/// and its hooks too.
pub fn git_start(root: &Path, args: &[&str]) -> Result<GitRead, GitError> {
    git_start_with(root, args, None)
}

fn git_start_with(root: &Path, args: &[&str], input: Option<Vec<u8>>) -> Result<GitRead, GitError> {
    let mut c = command(root, args);
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let start = Instant::now();
    let mut child = c.spawn().map_err(|e| GitError::start(args, &e))?;
    let pid = child.id() as i32;
    let (tx, out) = channel();
    // The wait is on its own thread, as a dead network mount can keep it
    // from ever ending.
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(move || {
            if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
                use std::io::Write;
                let _ = stdin.write_all(&bytes);
            }
            let _ = tx.send(wait(child));
        })
        .map_err(|e| GitError::start(args, &e))?;
    Ok(GitRead {
        root: root.into(),
        cmd: git_cmd(args).into(),
        locks: takes_lock(args),
        pid,
        out,
        start,
    })
}

/// Wait for git itself, not for its stderr to close: a hook may leave a
/// process behind that holds it. A git that failed has its words read for
/// up to [`GRACE`]; one that succeeded needs none.
fn wait(mut child: Child) -> std::io::Result<Output> {
    let (mut stdout, mut stderr) = (Vec::new(), child.stderr.take());
    let said = Arc::new(Mutex::new(Vec::new()));
    let (done, read) = channel();
    let into = said.clone();
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(move || {
            let mut b = [0; 4096];
            while let Some(n) = stderr.as_mut().and_then(|e| e.read(&mut b).ok()) {
                if n == 0 {
                    break;
                }
                into.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend_from_slice(&b[..n]);
            }
            let _ = done.send(());
        })?;
    if let Some(mut o) = child.stdout.take() {
        o.read_to_end(&mut stdout)?;
    }
    let status = child.wait()?;
    if !status.success() {
        let _ = read.recv_timeout(GRACE);
    }
    let stderr = std::mem::take(&mut *said.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

impl GitRead {
    /// How it ended, whatever its exit code; stopped at the time limit.
    pub fn output(self) -> Result<Output, GitError> {
        self.output_in(Duration::MAX)
    }

    /// [`GitRead::output`], stopped after `most` if that comes first.
    pub fn output_in(self, most: Duration) -> Result<Output, GitError> {
        let set = std::env::var(LIMIT_ENV)
            .ok()
            .filter(|s| !s.trim().is_empty());
        let limit = set.as_deref().and_then(seconds).unwrap_or(LIMIT).min(most);
        let left = limit.saturating_sub(self.start.elapsed());
        match self.out.recv_timeout(left) {
            Ok(out) => out.map_err(|e| GitError::start(&[&self.cmd], &e)),
            Err(_) => {
                self.stop();
                Err(GitError::timed_out(&self.cmd, limit, set.as_deref()))
            }
        }
    }

    /// SIGTERM, a grace, then SIGKILL, to git and every process under it.
    /// Windows ends the whole tree at once.
    fn stop(&self) {
        // Listed first: the parent of a hook goes when its git ends.
        let mut family = signal::family(self.pid);
        let all = |of: &[i32], sig| of.iter().filter(|p| signal::kill(**p, sig)).count() > 0;
        let ended = all(&family, signal::SIGTERM) && self.out.recv_timeout(GRACE).is_ok();
        if ended {
            // Reaped, so its pid is free for another process.
            family.retain(|p| *p != self.pid);
        }
        all(&family, signal::SIGKILL);
        if !ended {
            let _ = self.out.recv_timeout(GRACE);
            if self.locks {
                let ago = SystemTime::now().checked_sub(self.start.elapsed());
                drop_own_lock(&self.root, ago.unwrap_or_else(SystemTime::now));
            }
        }
    }
}

/// Remove the `index.lock` a git killed outright left, when it is new
/// enough to be that git's (or a hook's), not one made before it started,
/// at `since`. Coarse file times round down to a whole second or two.
pub fn drop_own_lock(root: &Path, since: SystemTime) {
    let Some(dir) = git_dir(root) else { return };
    let lock = dir.join("index.lock");
    let ours = std::fs::metadata(&lock)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t + Duration::from_secs(2) >= since);
    if ours {
        let _ = std::fs::remove_file(lock);
    }
}

/// Environment variables that override git's repository discovery or index.
/// When any is set, native `.git/` readers fall back to spawning `git`.
pub(crate) const GIT_ENV_OVERRIDES: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

pub(crate) fn has_git_env() -> bool {
    GIT_ENV_OVERRIDES
        .iter()
        .any(|v| std::env::var_os(v).is_some())
}

/// Resolved `.git` locations for a checkout without spawning `git`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDirs {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub work_tree: PathBuf,
}

/// Result of reading `HEAD` directly from `.git/` metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadState {
    Commit(String),
    Unborn,
    Unknown,
}

/// Resolve the git dir, common dir (shared across linked worktrees), and work
/// tree root by walking up from `root`. Returns `None` when `GIT_*` override
/// variables are set or `.git` metadata is absent/unreadable.
pub fn git_dirs(root: &Path) -> Option<GitDirs> {
    if has_git_env() {
        return None;
    }
    let work_tree = root.ancestors().find(|d| d.join(".git").exists())?;
    let dot = work_tree.join(".git");
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let meta = std::fs::symlink_metadata(&dot).ok()?;
        if !meta.is_file() || meta.len() > 8192 {
            return None;
        }
        let text = std::fs::read_to_string(&dot).ok()?;
        let raw = text.strip_prefix("gitdir:")?.trim();
        if raw.is_empty() {
            return None;
        }
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            work_tree.join(p)
        }
    };
    if !git_dir.is_dir() {
        return None;
    }
    let common_dir = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(c) => {
            let trimmed = c.trim();
            if trimmed.is_empty() {
                return None;
            }
            let p = Path::new(trimmed);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                git_dir.join(p)
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => git_dir.clone(),
        Err(_) => return None,
    };
    if !common_dir.is_dir() {
        return None;
    }
    Some(GitDirs {
        git_dir,
        common_dir,
        work_tree: work_tree.to_path_buf(),
    })
}

fn is_hex_oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn safe_ref_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\0')
        && !name.contains('\\')
        && !name
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
}

/// Resolve `HEAD` in pure Rust for normal repos, linked worktrees, symbolic
/// ref chains, and `packed-refs`. Returns [`HeadState::Unknown`] when `GIT_*`
/// overrides are set, refs use `reftable`, or files are unreadable/malformed.
pub fn read_head_native(root: &Path) -> HeadState {
    let Some(dirs) = git_dirs(root) else {
        return HeadState::Unknown;
    };
    if dirs.common_dir.join("reftable").exists() || dirs.git_dir.join("reftable").exists() {
        return HeadState::Unknown;
    }
    let Ok(mut cur) = std::fs::read_to_string(dirs.git_dir.join("HEAD")) else {
        return HeadState::Unknown;
    };
    for _ in 0..5 {
        let trimmed = cur.trim();
        let Some(target) = trimmed.strip_prefix("ref:").map(str::trim) else {
            return if is_hex_oid(trimmed) {
                HeadState::Commit(trimmed.to_string())
            } else {
                HeadState::Unknown
            };
        };
        if !safe_ref_name(target) {
            return HeadState::Unknown;
        }
        let target = target.to_string();
        let loose = match std::fs::read_to_string(dirs.git_dir.join(&target)) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::read_to_string(dirs.common_dir.join(&target)) {
                    Ok(t) => Some(t),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(_) => return HeadState::Unknown,
                }
            }
            Err(_) => return HeadState::Unknown,
        };
        if let Some(next) = loose {
            cur = next;
            continue;
        }
        let packed = match std::fs::read_to_string(dirs.common_dir.join("packed-refs")) {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return HeadState::Unborn,
            Err(_) => return HeadState::Unknown,
        };
        for line in packed.lines() {
            if line.starts_with('#') || line.starts_with('^') {
                continue;
            }
            if let Some((sha, name)) = line.split_once(' ')
                && name == target
            {
                return if is_hex_oid(sha) {
                    HeadState::Commit(sha.to_string())
                } else {
                    HeadState::Unknown
                };
            }
        }
        return HeadState::Unborn;
    }
    HeadState::Unknown
}

/// Read the checked-out branch name (`refs/heads/<name>`) directly from
/// `.git/HEAD` without spawning `git`. Returns `None` on detached HEAD,
/// non-branch refs, reftable repos, `GIT_*` overrides, or unreadable metadata.
pub fn read_branch_native(root: &Path) -> Option<String> {
    let dirs = git_dirs(root)?;
    if dirs.common_dir.join("reftable").exists() || dirs.git_dir.join("reftable").exists() {
        return None;
    }
    let head = std::fs::read_to_string(dirs.git_dir.join("HEAD")).ok()?;
    let target = head.trim().strip_prefix("ref:")?.trim();
    let branch = target.strip_prefix("refs/heads/")?;
    safe_ref_name(branch).then(|| branch.to_string())
}

/// Resolve `HEAD` to its commit SHA (`Ok(None)` when unborn), using the native
/// `.git/` reader first and falling back to `git rev-parse --verify -q HEAD`.
pub fn resolve_head(root: &Path) -> Result<Option<String>, GitError> {
    match read_head_native(root) {
        HeadState::Commit(sha) => Ok(Some(sha)),
        HeadState::Unborn => Ok(None),
        HeadState::Unknown => git_find(root, &["rev-parse", "--verify", "-q", "HEAD"])
            .map(|o| o.map(|s| s.trim().to_string())),
    }
}

/// The git dir of the worktree at `root`, from its `.git` dir or file.
pub fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let d = std::fs::read_to_string(&dot).ok()?;
    Some(root.join(d.strip_prefix("gitdir:")?.trim()))
}

fn stdout(root: &Path, args: &[&str], out: Output) -> Result<String, GitError> {
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(GitError::of(root, args, &out))
    }
}

/// Run a read-only git in `root`; its stdout, or why it failed.
pub fn git(root: &Path, args: &[&str]) -> Result<String, GitError> {
    stdout(root, args, git_start(root, args)?.output()?)
}

/// [`git`] for a command that writes (`revert`, `stash`): no time limit,
/// as stopping it half way would leave half of it behind.
pub fn git_write(root: &Path, args: &[&str]) -> Result<String, GitError> {
    let out = command(root, args)
        .output()
        .map_err(|e| GitError::start(args, &e))?;
    stdout(root, args, out)
}

/// [`git`] for a command whose exit 1 means "there is none" (`rev-parse
/// -q --verify`, `grep`): `None` then.
pub fn git_find(root: &Path, args: &[&str]) -> Result<Option<String>, GitError> {
    match git(root, args) {
        Err(e) if e.none() => Ok(None),
        r => r.map(Some),
    }
}

/// [`git_find`] with `input` written to stdin (for e.g. `check-ignore -z --stdin`).
pub fn git_find_stdin(
    root: &Path,
    args: &[&str],
    input: &[u8],
) -> Result<Option<String>, GitError> {
    match stdout(
        root,
        args,
        git_start_with(root, args, Some(input.to_vec()))?.output()?,
    ) {
        Err(e) if e.none() => Ok(None),
        r => r.map(Some),
    }
}

/// [`git`] for a walk of HEAD's history: empty with no git repo and before
/// the first commit, where git exits 128 and there is nothing to walk.
pub fn git_history(root: &Path, args: &[&str]) -> Result<String, GitError> {
    git(root, args).or_else(|e| {
        let nothing = !in_git(root) || e.said_no() && matches!(resolve_head(root), Ok(None));
        if nothing { Ok(String::new()) } else { Err(e) }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn failed(code: i32, stderr: &str) -> GitError {
        use std::os::unix::process::ExitStatusExt;
        let out = Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        };
        GitError::of(
            Path::new("/no/such/place"),
            &["-c", "a=b", "status", "-z"],
            &out,
        )
    }

    /// int-t08761#ac8: one classifier names the cause and its fix, with
    /// git's own line, in any locale.
    #[test]
    fn a_failure_is_named_with_its_fix() {
        let e = failed(
            128,
            "warning: unable to access '/x/.gitconfig': Permission denied\n\
             fatal: detected dubious ownership in repository at '/r'\n\
             To add an exception for this directory, call:\n\n\
             \tgit config --global --add safe.directory '/r x'\n",
        );
        assert_eq!(e.fault, GitFault::Owner);
        assert_eq!(
            e.to_string(),
            "git status failed: fatal: detected dubious ownership in repository at '/r'; \
             if you trust this checkout, run `git config --global --add safe.directory '/r x'`"
        );
        // A translated git still prints the command.
        let e = failed(
            128,
            "Schwerwiegend: zweifelhafte Eigentumsverhältnisse\n\
             \tgit config --global --add safe.directory /r\n",
        );
        assert_eq!(e.fault, GitFault::Owner);
        assert!(e.to_string().contains("failed: Schwerwiegend: "), "{e}");
        // Git warns of an entry it skips, when it refuses and when it works.
        let warns = "warning: safe.directory 'relative/dir' not absolute\n";
        let e = failed(
            128,
            &format!("{warns}fatal: no\n\tgit config --global --add safe.directory /r\n"),
        );
        assert_eq!(
            e.fix.as_deref(),
            Some("if you trust this checkout, run `git config --global --add safe.directory /r`")
        );
        for code in [1, 128] {
            let e = failed(code, warns);
            assert_ne!(e.fault, GitFault::Owner, "only a warning: {e}");
        }

        // Apple's shim exits 1, which is not "there is none".
        let e = failed(
            1,
            "xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), missing xcrun at: /x\n",
        );
        assert!(
            e.fault == GitFault::DevTools && !e.none() && !e.said_no(),
            "{e:?}"
        );
        assert!(
            e.to_string().ends_with("; run `xcode-select --install`"),
            "{e}"
        );

        let e = failed(128, "fatal: not a git repository\n");
        assert_eq!(e.fault, GitFault::NoRepo);
        assert_eq!(failed(128, "").to_string(), "git status failed (exit 128)");

        let e = GitError::start(
            &["log"],
            &std::io::Error::from(std::io::ErrorKind::NotFound),
        );
        assert_eq!(e.fault, GitFault::Missing);
        assert!(e.to_string().contains("git is not on PATH"), "{e}");
    }

    /// int-7kc2k6#ac2: a `status` told to take no lock holds none, so the
    /// `index.lock` found when it is killed is left to the git that made it.
    #[test]
    fn only_a_status_that_may_lock_drops_a_lock() {
        assert!(takes_lock(&["status", "--porcelain"]));
        assert!(takes_lock(&["-c", "a=b", "status"]));
        assert!(!takes_lock(&["--no-optional-locks", "status"]));
        assert!(!takes_lock(&["diff"]));
    }

    /// int-t08761#ac12: a limit that is no number of seconds is named, not
    /// asked for again.
    #[test]
    fn a_limit_that_was_not_used_is_named() {
        assert_eq!(seconds(" 120 "), Some(Duration::from_secs(120)));
        for bad in ["120s", "0", "-1", "1.5"] {
            let e = GitError::timed_out("status", LIMIT, Some(bad)).to_string();
            assert!(
                e.contains(&format!("KTESIO_GIT_TIMEOUT_S={bad:?} was not used")),
                "{e}"
            );
        }
        for good in [None, Some("120")] {
            let e = GitError::timed_out("status", LIMIT, good).to_string();
            assert!(e.ends_with("gives a slow repo more seconds"), "{e}");
        }
    }

    /// int-dt2t6z#ac1: pure-Rust .git/ reader resolves HEAD, branch name, and
    /// common git directory for normal repos, unborn repos, detached HEAD,
    /// symbolic refs, packed-refs, subdirectories, and linked worktrees, and
    /// falls back cleanly on reftable or malformed metadata.
    #[test]
    fn native_git_metadata_reader_matches_git() {
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let base = std::env::temp_dir().join(format!("ktesio-native-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let _guard = Clean(base.clone());
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let run_git = |dir: &Path, args: &[&str]| -> String {
            let o = Command::new("git")
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "user.name=T",
                    "-c",
                    "user.email=t@e",
                ])
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                o.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&o.stderr)
            );
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };

        // Unborn repo.
        run_git(&repo, &["init", "-q", "-b", "main"]);
        assert_eq!(read_head_native(&repo), HeadState::Unborn);
        assert_eq!(read_branch_native(&repo).as_deref(), Some("main"));
        assert_eq!(resolve_head(&repo).unwrap(), None);

        // Normal commit + subdir resolution.
        std::fs::create_dir_all(repo.join("sub/dir")).unwrap();
        std::fs::write(repo.join("sub/dir/a.txt"), "hello\n").unwrap();
        run_git(&repo, &["add", "-A"]);
        run_git(&repo, &["commit", "-qm", "first"]);
        let sha1 = run_git(&repo, &["rev-parse", "HEAD"]);
        assert_eq!(read_head_native(&repo), HeadState::Commit(sha1.clone()));
        assert_eq!(
            read_head_native(&repo.join("sub/dir")),
            HeadState::Commit(sha1.clone())
        );
        assert_eq!(
            read_branch_native(&repo.join("sub/dir")).as_deref(),
            Some("main")
        );

        // Packed-refs resolution (loose ref removed after pack-refs --all).
        run_git(&repo, &["pack-refs", "--all", "--prune"]);
        assert!(!repo.join(".git/refs/heads/main").exists());
        assert_eq!(read_head_native(&repo), HeadState::Commit(sha1.clone()));

        // Chained symbolic ref: HEAD -> refs/heads/alias -> refs/heads/main.
        std::fs::write(repo.join(".git/refs/heads/alias"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/alias\n").unwrap();
        assert_eq!(read_head_native(&repo), HeadState::Commit(sha1.clone()));
        assert_eq!(read_branch_native(&repo).as_deref(), Some("alias"));
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();

        // Linked worktree with shared common_dir and packed/loose branch.
        let wt = base.join("wt");
        run_git(
            &repo,
            &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()],
        );
        let dirs = git_dirs(&wt).expect("worktree dirs");
        assert_eq!(
            std::fs::canonicalize(&dirs.common_dir).unwrap(),
            std::fs::canonicalize(repo.join(".git")).unwrap()
        );
        assert_eq!(read_branch_native(&wt).as_deref(), Some("feat"));
        assert_eq!(read_head_native(&wt), HeadState::Commit(sha1.clone()));

        // Detached HEAD in worktree.
        run_git(&wt, &["checkout", "-q", "--detach", "HEAD"]);
        assert_eq!(read_branch_native(&wt), None);
        assert_eq!(read_head_native(&wt), HeadState::Commit(sha1.clone()));

        // Malformed HEAD & reftable fall back cleanly to Unknown.
        std::fs::write(dirs.git_dir.join("HEAD"), "not-a-sha\n").unwrap();
        assert_eq!(read_head_native(&wt), HeadState::Unknown);
        std::fs::write(
            dirs.git_dir.join("HEAD"),
            "ref: refs/heads/../../etc/passwd\n",
        )
        .unwrap();
        assert_eq!(read_head_native(&wt), HeadState::Unknown);
        std::fs::write(dirs.git_dir.join("HEAD"), format!("{sha1}\n")).unwrap();
        std::fs::create_dir_all(dirs.git_dir.join("reftable")).unwrap();
        assert_eq!(read_head_native(&wt), HeadState::Unknown);
        assert_eq!(read_branch_native(&wt), None);
    }
}
