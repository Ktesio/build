//! Every git ktb reads from goes through here: a git that fails, is
//! missing or refuses the checkout is a [`GitError`] with git's own first
//! line, never an empty answer. A caller that can do without says so with
//! `.ok()`. Git writes of `verify` (staging, the commit) have their own
//! runner, with a lock wait and the commit's time limit.

use std::fmt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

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

/// Run git in `root` and return how it ended, whatever its exit code.
pub fn git_output(root: &Path, args: &[&str]) -> Result<Output, GitError> {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| GitError::start(args, &e))
}

/// Run git in `root`; its stdout, or why it failed.
pub fn git(root: &Path, args: &[&str]) -> Result<String, GitError> {
    let out = git_output(root, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(GitError::of(root, args, &out))
    }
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
