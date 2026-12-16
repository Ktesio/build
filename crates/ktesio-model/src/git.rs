//! Every git ktb reads from goes through here: a git that fails, is
//! missing or refuses the checkout is a [`GitError`] with git's own first
//! line, never an empty answer. A caller that can do without says so with
//! `.ok()`. A git that hangs is stopped at a time limit, so it costs an MCP
//! server one call, not the session. Git writes of `verify` (staging, the
//! commit) have their own runner, with a lock wait and the commit's limit.

use std::fmt;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use crate::signal;

/// Seconds one read-only git call may take, over [`LIMIT`].
const LIMIT_ENV: &str = "KTESIO_GIT_TIMEOUT_S";

/// The time limit of a read: long enough for a `git status` of a huge
/// checkout on a cold disk, and under the 60 s Codex gives a tool call.
const LIMIT: Duration = Duration::from_secs(45);

/// After SIGTERM, on which git removes its `index.lock`, and after SIGKILL.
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

    fn timed_out(cmd: &str, limit: Duration) -> GitError {
        GitError {
            fault: GitFault::TimedOut,
            code: None,
            line: format!("no answer in {} s, so it was stopped", limit.as_secs()),
            cmd: cmd.into(),
            fix: Some(format!(
                "a `core.fsmonitor` hook or a network mount may hang: see that `git status` ends; \
                 {LIMIT_ENV} gives a slow repo more seconds"
            )),
        }
    }

    /// The one classifier. Git's messages follow the user's locale, so it
    /// goes by words no translation changes: the `safe.directory` command
    /// git prints, and the names of Apple's tools.
    fn of(root: &Path, args: &[&str], out: &Output) -> GitError {
        let err = String::from_utf8_lossy(&out.stderr);
        let (fault, fix) = if let Some(l) = err.lines().find(|l| l.contains("safe.directory")) {
            (
                GitFault::Owner,
                Some(format!("if you trust this checkout, run `{}`", plain(l))),
            )
        } else if err.contains("dubious ownership") {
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

/// Whether a git gets its own process group, so that stopping it stops the
/// hooks it runs. Not with a terminal, where Ctrl-C must reach it.
pub fn own_group() -> bool {
    !(std::io::stdin().is_terminal() || std::io::stderr().is_terminal())
}

fn limit() -> Duration {
    std::env::var(LIMIT_ENV)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|s| *s > 0)
        .map_or(LIMIT, Duration::from_secs)
}

/// A read-only git that was started; [`GitRead::output`] waits for it.
pub struct GitRead {
    root: PathBuf,
    cmd: String,
    /// What [`signal::kill`] takes: minus its group, or its pid.
    target: i32,
    out: Receiver<std::io::Result<Output>>,
    start: Instant,
}

/// Start a read-only git in `root`, for a caller with other work to do
/// meanwhile. One left unread ends by itself.
pub fn git_start(root: &Path, args: &[&str]) -> Result<GitRead, GitError> {
    let mut c = command(root, args);
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let group = own_group();
    #[cfg(unix)]
    if group {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let start = Instant::now();
    let child = c.spawn().map_err(|e| GitError::start(args, &e))?;
    let pid = child.id() as i32;
    let (tx, out) = channel();
    // The wait is on its own thread, as a pipe a stopped hook's child still
    // holds, or a dead network mount, can keep it from ever ending.
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(move || {
            let _ = tx.send(child.wait_with_output());
        })
        .map_err(|e| GitError::start(args, &e))?;
    Ok(GitRead {
        root: root.into(),
        cmd: git_cmd(args).into(),
        target: if group { -pid } else { pid },
        out,
        start,
    })
}

impl GitRead {
    /// How it ended, whatever its exit code; stopped at the time limit.
    pub fn output(self) -> Result<Output, GitError> {
        let limit = limit();
        let left = limit.saturating_sub(self.start.elapsed());
        match self.out.recv_timeout(left) {
            Ok(out) => out.map_err(|e| GitError::start(&[&self.cmd], &e)),
            Err(_) => {
                self.stop();
                Err(GitError::timed_out(&self.cmd, limit))
            }
        }
    }

    /// SIGTERM, a grace, then SIGKILL, to its hooks too when it has its own
    /// group. Windows ends the whole tree at once.
    fn stop(&self) {
        let asked = signal::kill(self.target, signal::SIGTERM);
        let ended = asked && self.out.recv_timeout(GRACE).is_ok();
        // A hook may outlive its git: the group is there while one does.
        if !ended || self.target < 0 {
            signal::kill(self.target, signal::SIGKILL);
        }
        if !ended {
            let _ = self.out.recv_timeout(GRACE);
            // The one read that takes the lock, to save fresh file times.
            // At a terminal git itself ended on SIGTERM, and took it along.
            if self.cmd == "status" && (self.target < 0 || !asked) {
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

/// [`git`] for a walk of HEAD's history: empty with no git repo and before
/// the first commit, where git exits 128 and there is nothing to walk.
pub fn git_history(root: &Path, args: &[&str]) -> Result<String, GitError> {
    git(root, args).or_else(|e| {
        let nothing = !in_git(root)
            || e.said_no()
                && matches!(
                    git_find(root, &["rev-parse", "--verify", "-q", "HEAD"]),
                    Ok(None)
                );
        if nothing { Ok(String::new()) } else { Err(e) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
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
    #[cfg(unix)]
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
}
