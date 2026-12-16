//! A `git commit` with a time limit, `[verify] commit_timeout_s`: a hook
//! or a signing prompt that never ends costs that long, not the session
//! (an MCP server answers one call at a time).

use std::fs::File;
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Between SIGTERM, on which git removes its `index.lock`, and SIGKILL.
#[cfg(unix)]
const TERM_GRACE: Duration = Duration::from_secs(2);

/// How a time-limited git ended.
pub(crate) enum Ended {
    /// It exited: how, and what it printed.
    Done(Output),
    /// It ran past the limit and was stopped. `landed` when HEAD moved
    /// anyway (the commit was made and a `post-commit` hook hung), `None`
    /// when HEAD could not be read. `hooks` when its hooks were stopped
    /// with it, not git alone.
    Stopped { landed: Option<bool>, hooks: bool },
}

/// What a commit stopped at its time limit says.
pub(crate) fn stopped(limit: Duration) -> String {
    format!(
        "git commit was stopped after {} s, before it finished: a hook (`core.hooksPath` or .git/hooks) or commit signing (`commit.gpgsign`) did not end. Raise `[verify] commit_timeout_s` in ktesio.toml for a slow hook, or find what it waits on",
        limit.as_secs()
    )
}

/// What a stopped commit says when HEAD could not be read after it.
pub(crate) fn unsure(limit: Duration) -> String {
    format!(
        "{}. HEAD could not be read afterwards, so the commit may have landed: the index was left as it is; check `git log -1` before you verify again",
        stopped(limit)
    )
}

/// The time limit `[verify] commit_timeout_s` gives a commit in `root`,
/// for the callers that have no config at hand.
pub(crate) fn limit_in(root: &Path) -> Duration {
    let s = ktesio_model::Config::load(root)
        .map(|c| c.verify.commit_timeout_s)
        .unwrap_or_else(|_| ktesio_model::Verify::default().commit_timeout_s);
    Duration::from_secs(s.max(1))
}

/// Run git in `root` with `input` on stdin, for up to `limit`. Its stdin,
/// stdout and stderr are new files only this user can read, not pipes, so
/// a hook's child left running holds nothing of ktb's. Past the limit git
/// gets SIGTERM, then SIGKILL after [`TERM_GRACE`]: with no terminal, its
/// whole process group, hooks included; with one (on stdin or stderr), git
/// alone, which keeps ktb's group so a passphrase prompt on the terminal
/// can still read it and Ctrl-C still reaches it.
pub(crate) fn run(
    root: &Path,
    args: &[&str],
    input: &str,
    limit: Duration,
) -> std::io::Result<Ended> {
    let mut files = Scratch::default();
    let mut stdin = files.file("in")?;
    stdin.write_all(input.as_bytes())?;
    stdin.seek(SeekFrom::Start(0))?;
    let mut out = files.file("out")?;
    let mut err = files.file("err")?;
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(root)
        .args(args)
        .stdin(stdin)
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?);
    let group = !(std::io::stdin().is_terminal() || std::io::stderr().is_terminal());
    #[cfg(unix)]
    if group {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let before = head_or_ask(root);
    // Coarse file times (a whole second on some file systems) round down.
    let started = SystemTime::now() - Duration::from_secs(2);
    let t0 = Instant::now();
    let mut child = c.spawn()?;
    let mut pause = Duration::from_millis(2);
    loop {
        if let Some(status) = child.try_wait()? {
            let read = |f: &mut File| {
                let mut b = Vec::new();
                let _ = f
                    .seek(SeekFrom::Start(0))
                    .and_then(|_| f.read_to_end(&mut b));
                b
            };
            return Ok(Ended::Done(Output {
                status,
                stdout: read(&mut out),
                stderr: read(&mut err),
            }));
        }
        if t0.elapsed() >= limit {
            break;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
    let forced = stop(&mut child, group);
    let landed = match (before, head_or_ask(root)) {
        (Head::Unknown, _) | (_, Head::Unknown) => None,
        (b, a) => Some(b != a),
    };
    if forced && landed == Some(false) {
        drop_own_lock(root, started);
    }
    Ok(Ended::Stopped {
        landed,
        hooks: group,
    })
}

/// SIGTERM, a grace, then SIGKILL; reaped after. Whether git had to be
/// killed outright, with no chance to remove its `index.lock`.
fn stop(child: &mut std::process::Child, group: bool) -> bool {
    #[cfg(unix)]
    {
        // Never ktb's own group: with `group` off git is in it.
        let target = if group {
            format!("-{}", child.id())
        } else {
            child.id().to_string()
        };
        let signal = |sig: &str| {
            Command::new("kill")
                .args([sig, "--", &target])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        signal("-TERM");
        let mut reaped = false;
        let t0 = Instant::now();
        // Hooks that clean up on SIGTERM get the grace too, git or not.
        while t0.elapsed() < TERM_GRACE {
            reaped = reaped || matches!(child.try_wait(), Ok(Some(_)));
            if reaped && !(group && signal("-0")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // Git unreaped, or its group still holding a hook, keeps the id
        // from being reused: it still names what was started.
        if !reaped || group {
            signal("-KILL");
        }
        let _ = child.wait();
        !reaped
    }
    #[cfg(not(unix))]
    {
        // TerminateProcess: git gets no chance to clean up.
        let _ = group;
        let _ = child.kill();
        let _ = child.wait();
        true
    }
}

/// Remove the `index.lock` a git killed outright left, when it is new
/// enough to be that git's (or a hook's), not one made before it started.
fn drop_own_lock(root: &Path, started: SystemTime) {
    let Some(dir) = git_dir(root) else { return };
    let lock = dir.join("index.lock");
    let ours = std::fs::metadata(&lock)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t >= started);
    if ours {
        let _ = std::fs::remove_file(lock);
    }
}

/// What HEAD names.
#[derive(PartialEq)]
enum Head {
    /// A commit.
    At(String),
    /// A branch with no commit yet.
    Unborn,
    /// Not readable here: a reftable, or a git dir found another way.
    Unknown,
}

/// [`head`], asking git (one `rev-parse`) when the files can't tell.
fn head_or_ask(root: &Path) -> Head {
    match head(root) {
        Head::Unknown => {}
        h => return h,
    }
    let Ok(out) = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "-q", "--verify", "HEAD"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Head::Unknown;
    };
    match out.status.code() {
        Some(0) => Head::At(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Some(1) => Head::Unborn,
        _ => Head::Unknown,
    }
}

/// The commit checked out at `root`, read from its git dir's files when
/// they tell, else from one `rev-parse`.
pub(crate) fn head_commit(root: &Path) -> Option<String> {
    match head_or_ask(root) {
        Head::At(sha) => Some(sha),
        _ => None,
    }
}

/// The git dir of the worktree at `root`, from its `.git` dir or file.
pub(crate) fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let d = std::fs::read_to_string(&dot).ok()?;
    Some(root.join(d.strip_prefix("gitdir:")?.trim()))
}

/// The commit HEAD names, read from the git dir's files: no git process.
fn head(root: &Path) -> Head {
    let Some(dir) = git_dir(root) else {
        return Head::Unknown;
    };
    // A linked worktree keeps its branches in the main git dir.
    let common =
        std::fs::read_to_string(dir.join("commondir")).map_or(dir.clone(), |c| dir.join(c.trim()));
    if common.join("reftable").exists() {
        return Head::Unknown;
    }
    let Ok(mut at) = std::fs::read_to_string(dir.join("HEAD")) else {
        return Head::Unknown;
    };
    for _ in 0..5 {
        let Some(name) = at.trim().strip_prefix("ref:").map(str::trim) else {
            let sha = at.trim();
            let ok = sha.len() >= 40 && sha.chars().all(|c| c.is_ascii_hexdigit());
            return if ok {
                Head::At(sha.to_string())
            } else {
                Head::Unknown
            };
        };
        let name = name.to_string();
        at = match std::fs::read_to_string(dir.join(&name))
            .or_else(|_| std::fs::read_to_string(common.join(&name)))
        {
            Ok(t) => t,
            Err(_) => {
                let packed = match std::fs::read_to_string(common.join("packed-refs")) {
                    Ok(p) => p,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(_) => return Head::Unknown,
                };
                match packed
                    .lines()
                    .find_map(|l| l.split_once(' ').filter(|(_, r)| *r == name))
                {
                    Some((sha, _)) => sha.to_string(),
                    None => return Head::Unborn,
                }
            }
        };
    }
    Head::Unknown
}

/// The files a bounded git reads its stdin from and writes its output
/// to, removed when it ends.
#[derive(Default)]
struct Scratch {
    made: Vec<PathBuf>,
}

impl Scratch {
    /// A new file in the temp folder that only this user can read, under a
    /// name no file had: one planted there first is never opened.
    fn file(&mut self, what: &str) -> std::io::Result<File> {
        static N: AtomicU32 = AtomicU32::new(0);
        let base = std::env::temp_dir();
        for _ in 0..64 {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let salt = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let p = base.join(format!(
                "ktb-git-{}-{n}-{salt:x}.{what}",
                std::process::id()
            ));
            let mut o = std::fs::OpenOptions::new();
            o.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            match o.open(&p) {
                Ok(f) => {
                    self.made.push(p);
                    return Ok(f);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "no free name for a temp file",
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for p in &self.made {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scratch files are new, private and gone when it is.
    #[test]
    fn scratch_files_are_private_and_removed() {
        let mut s = Scratch::default();
        let mut f = s.file("in").unwrap();
        f.write_all(b"x").unwrap();
        let p = s.made[0].clone();
        assert!(p.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let q = s.file("in").unwrap();
        drop((f, q));
        assert_ne!(s.made[0], s.made[1]);
        let made = s.made.clone();
        drop(s);
        assert!(made.iter().all(|p| !p.exists()));
    }
}
