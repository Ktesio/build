//! A `git commit` with a time limit, `[verify] commit_timeout_s`: a hook
//! or a signing prompt that never ends costs that long, not the session
//! (an MCP server answers one call at a time).

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Between SIGTERM, on which git removes its `index.lock`, and SIGKILL.
#[cfg(unix)]
const TERM_GRACE: Duration = Duration::from_secs(2);

/// How a time-limited git ended.
pub(crate) enum Ended {
    /// It exited: how, and what it printed.
    Done(Output),
    /// It ran past the limit and was stopped. `landed` when HEAD moved
    /// anyway: the commit was made and a `post-commit` hook hung.
    Stopped { landed: bool },
}

/// What a commit stopped at its time limit says.
pub(crate) fn stopped(limit: Duration) -> String {
    format!(
        "git commit was stopped after {} s, before it finished: a hook (`core.hooksPath` or .git/hooks) or commit signing (`commit.gpgsign`) did not end. Raise `[verify] commit_timeout_s` in ktesio.toml for a slow hook, or find what it waits on",
        limit.as_secs()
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
/// stdout and stderr are files, not pipes, so a hook's child left running
/// holds nothing of ktb's. Past the limit git gets SIGTERM, then SIGKILL
/// after [`TERM_GRACE`]: with no terminal, its whole process group, hooks
/// included; with one, git alone, which keeps ktb's group so a passphrase
/// prompt on the terminal can still read it.
pub(crate) fn run(
    root: &Path,
    args: &[&str],
    input: &str,
    limit: Duration,
) -> std::io::Result<Ended> {
    let files = Scratch::new();
    std::fs::write(&files.input, input)?;
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(root)
        .args(args)
        .stdin(std::fs::File::open(&files.input)?)
        .stdout(std::fs::File::create(&files.out)?)
        .stderr(std::fs::File::create(&files.err)?);
    let group = !std::io::stdin().is_terminal();
    #[cfg(unix)]
    if group {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let before = head(root);
    let t0 = Instant::now();
    let mut child = c.spawn()?;
    let mut pause = Duration::from_millis(2);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Ended::Done(Output {
                status,
                stdout: std::fs::read(&files.out).unwrap_or_default(),
                stderr: std::fs::read(&files.err).unwrap_or_default(),
            }));
        }
        if t0.elapsed() >= limit {
            break;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
    stop(&mut child, group);
    Ok(Ended::Stopped {
        landed: head(root) != before,
    })
}

/// SIGTERM, a grace, then SIGKILL; reaped after.
fn stop(child: &mut std::process::Child, group: bool) {
    #[cfg(unix)]
    {
        // Never ktb's own group: with `group` off git is in it.
        let target = if group {
            format!("-{}", child.id())
        } else {
            child.id().to_string()
        };
        let signal = |sig: &str| {
            let _ = Command::new("kill")
                .args(["-s", sig, "--", &target])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        };
        signal("TERM");
        let t0 = Instant::now();
        while t0.elapsed() < TERM_GRACE {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Still running, so not reaped: its id still names it.
        signal("KILL");
    }
    #[cfg(not(unix))]
    let _ = group;
    let _ = child.kill();
    let _ = child.wait();
}

/// The commit HEAD names, read from the git dir's files: no git process.
/// `None` when HEAD is unborn or its ref can't be read here (a reftable).
pub(crate) fn head(root: &Path) -> Option<String> {
    let dot = root.join(".git");
    let dir = if dot.is_dir() {
        dot
    } else {
        let d = std::fs::read_to_string(&dot).ok()?;
        root.join(d.strip_prefix("gitdir:")?.trim())
    };
    // A linked worktree keeps its branches in the main git dir.
    let common =
        std::fs::read_to_string(dir.join("commondir")).map_or(dir.clone(), |c| dir.join(c.trim()));
    let mut at = std::fs::read_to_string(dir.join("HEAD")).ok()?;
    for _ in 0..5 {
        let Some(name) = at.trim().strip_prefix("ref:").map(str::trim) else {
            let sha = at.trim();
            return sha
                .chars()
                .all(|c| c.is_ascii_hexdigit())
                .then(|| sha.to_string())
                .filter(|s| s.len() >= 40);
        };
        let name = name.to_string();
        at = match std::fs::read_to_string(dir.join(&name))
            .or_else(|_| std::fs::read_to_string(common.join(&name)))
        {
            Ok(t) => t,
            Err(_) => {
                let packed = std::fs::read_to_string(common.join("packed-refs")).ok()?;
                packed
                    .lines()
                    .find_map(|l| l.split_once(' ').filter(|(_, r)| *r == name))
                    .map(|(sha, _)| sha.to_string())?
            }
        };
    }
    None
}

/// The files a bounded git reads its stdin from and writes its output
/// to, removed when it ends.
struct Scratch {
    input: PathBuf,
    out: PathBuf,
    err: PathBuf,
}

impl Scratch {
    fn new() -> Scratch {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir();
        let name = |what: &str| base.join(format!("ktb-git-{}-{n}.{what}", std::process::id()));
        Scratch {
            input: name("in"),
            out: name("out"),
            err: name("err"),
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for p in [&self.input, &self.out, &self.err] {
            let _ = std::fs::remove_file(p);
        }
    }
}
