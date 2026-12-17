//! The cap question of a goal run. When the metered spend reaches the cap
//! while a session runs, the session keeps going and the person is asked:
//! keep it running, pause it, or kill it. No answer within `[run]
//! cap_wait_s` pauses it. A paused session (its process groups stopped)
//! waits for continue, redo or kill. The state lives in `goal_runs`, so
//! `ktb run --answer` from any shell and `ktb status` see it.

use std::time::{Duration, Instant};

use ktesio_hosts::Watch;
use ktesio_model::{Error, Result};
use ktesio_store::Store;
use ktesio_store::rusqlite::{OptionalExtension, params};

/// Answers while the session still runs, and while it is paused.
pub const ASKING: &[&str] = &["keep", "pause", "kill"];
pub const PAUSED: &[&str] = &["continue", "redo", "kill"];

fn st(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(ktesio_store::sql_error("state", &e))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `(ask, answer, ask_at, ask_part)` of a goal run.
fn state(store: &Store, run: &str) -> Result<(String, String, i64, String)> {
    store
        .conn
        .query_row(
            "SELECT ask, answer, ask_at, ask_part FROM goal_runs WHERE id=?1",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(st)
}

fn set(store: &Store, run: &str, ask: &str, part: Option<&str>) -> Result<()> {
    store
        .conn
        .execute(
            "UPDATE goal_runs SET ask=?2, answer='', ask_at=CASE WHEN ?2='asking' THEN ?3 ELSE ask_at END,
               ask_part=coalesce(?4, ask_part) WHERE id=?1",
            params![run, ask, now(), part],
        )
        .map_err(st)?;
    Ok(())
}

/// The person chose to let `part`'s session run past the cap.
pub fn kept(store: &Store, run: &str, part: &str) -> Result<bool> {
    let (ask, _, _, p) = state(store, run)?;
    Ok(ask == "kept" && p == part)
}

/// Let `part`'s next session run past the cap (a redo).
pub fn keep(store: &Store, run: &str, part: &str) -> Result<()> {
    set(store, run, "kept", Some(part))
}

/// How a session's cap question ended, once the session is over.
pub fn outcome(store: &Store, run: &str) -> Result<String> {
    Ok(state(store, run)?.0)
}

/// Start a part's session with no question open.
pub fn reset(store: &Store, run: &str, part: &str) -> Result<()> {
    if !kept(store, run, part)? {
        set(store, run, "", Some(part))?;
    }
    Ok(())
}

/// The session's process group and the nested groups it listed that may
/// be signalled ([`ktesio_hosts::listed_groups`]).
#[cfg_attr(not(unix), allow(dead_code))]
fn groups(pgid: u32, pids: &std::path::Path) -> Vec<u32> {
    let mut groups = vec![pgid];
    if let Ok(t) = std::fs::read_to_string(pids) {
        groups.extend(ktesio_hosts::listed_groups(&t));
    }
    groups
}

/// Signal the session's process group and the nested groups it listed.
fn signal(sig: &str, pgid: u32, pids: &std::path::Path) {
    #[cfg(unix)]
    {
        for g in groups(pgid, pids) {
            let _ = std::process::Command::new("kill")
                .args(["-s", sig, "--", &format!("-{g}")])
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    #[cfg(not(unix))]
    let _ = (sig, pgid, pids);
}

/// One watch of a running session: ask at the cap, act on the answer.
pub struct Asker<'a> {
    pub store: &'a Store,
    pub run: &'a str,
    /// The part whose session runs.
    pub part: String,
    pub wait: Duration,
    pub pids: &'a std::path::Path,
    /// Why the cap is reached, once asked.
    pub why: String,
    /// Lines typed on a terminal, when the run has one.
    pub typed: Option<std::sync::mpsc::Receiver<String>>,
}

impl Asker<'_> {
    fn answer(&mut self) -> Result<String> {
        if let Some(rx) = &self.typed {
            if let Ok(l) = rx.try_recv() {
                let l = l.trim().to_ascii_lowercase();
                if !l.is_empty() {
                    write(self.store, Some(self.run), &l)?;
                }
            }
        }
        Ok(state(self.store, self.run)?.1)
    }

    pub fn tick(&mut self, over: Option<String>, pgid: u32) -> Result<Watch> {
        let (ask, _, at, _) = state(self.store, self.run)?;
        match ask.as_str() {
            "kept" | "killed" | "redo" => Ok(Watch::Go),
            "asking" => {
                match self.answer()?.as_str() {
                    "keep" => set(self.store, self.run, "kept", None)?,
                    "kill" => {
                        set(self.store, self.run, "killed", None)?;
                        return Ok(Watch::Stop);
                    }
                    "pause" => return self.pause(pgid),
                    _ if now() - at >= self.wait.as_secs() as i64 => {
                        eprintln!(
                            "ktb: no answer in {} min: pausing {}",
                            self.wait.as_secs() / 60,
                            self.part
                        );
                        return self.pause(pgid);
                    }
                    _ => {}
                }
                Ok(Watch::Go)
            }
            _ => {
                let Some(why) = over else {
                    return Ok(Watch::Go);
                };
                set(self.store, self.run, "asking", Some(&self.part))?;
                eprintln!(
                    "ktb: {why} while {} runs. It keeps running for now. Answer within {} min, or it pauses:\n  ktb run --answer keep    let it run past the cap\n  ktb run --answer pause   stop it where it is, to inspect\n  ktb run --answer kill    end it; its commits stay, its other work is stashed",
                    self.part,
                    self.wait.as_secs() / 60
                );
                if std::io::IsTerminal::is_terminal(&std::io::stdin()) && self.typed.is_none() {
                    eprintln!("  (or type keep, pause or kill here)");
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let mut l = String::new();
                        while std::io::stdin().read_line(&mut l).unwrap_or(0) > 0 {
                            if tx.send(std::mem::take(&mut l)).is_err() {
                                break;
                            }
                        }
                    });
                    self.typed = Some(rx);
                }
                self.why = why;
                Ok(Watch::Go)
            }
        }
    }

    /// Stop the session's processes and wait for continue, redo or kill.
    fn pause(&mut self, pgid: u32) -> Result<Watch> {
        if !cfg!(unix) {
            eprintln!(
                "ktb: pausing needs a Unix system; killing {} instead",
                self.part
            );
            set(self.store, self.run, "killed", None)?;
            return Ok(Watch::Stop);
        }
        signal("STOP", pgid, self.pids);
        set(self.store, self.run, "paused", None)?;
        eprintln!(
            "ktb: {} is paused. Inspect the tree, then:\n  ktb run --answer continue   resume it past the cap\n  ktb run --answer redo       end it, stash its uncommitted work and start the part over\n  ktb run --answer kill       end it; its commits stay, its other work is stashed",
            self.part
        );
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let next = match self.answer()?.as_str() {
                // Ctrl-C ends the paused session; the run stops itself.
                _ if ktesio_model::signal::caught().is_some() => Some(("", Watch::Stop)),
                "continue" => Some(("kept", Watch::Go)),
                "redo" => Some(("redo", Watch::Stop)),
                "kill" => Some(("killed", Watch::Stop)),
                _ => None,
            };
            if let Some((ask, w)) = next {
                // Resumed first: a stopped process can't take the end signal.
                signal("CONT", pgid, self.pids);
                set(self.store, self.run, ask, None)?;
                return Ok(w);
            }
        }
    }
}

/// A nested run found the cap reached before an attempt: wait while the
/// question is open. True when the person kept `part`'s session running.
/// No question within a few seconds (no goal session watching) is a no,
/// and so is Ctrl-C, SIGTERM or SIGHUP, or a goal run whose `ktb` died
/// with the question open (its lock is free, dec-mf02m6). A paused
/// question waits as long as the goal run lives.
pub fn wait_kept(store: &Store, run: &str, part: &str) -> Result<bool> {
    // An in-memory store has no cache folder: no lock to check.
    let cache = store.path.parent().filter(|p| !p.as_os_str().is_empty());
    let mut quiet = Instant::now();
    loop {
        if ktesio_model::signal::caught().is_some() {
            return Ok(false);
        }
        let (ask, _, _, p) = state(store, run)?;
        if ask == "kept" && p == part {
            return Ok(true);
        }
        if cache.is_some_and(|c| !ktesio_guard::goal_alive(c, run)) {
            return Ok(false);
        }
        match ask.as_str() {
            "asking" | "paused" => quiet = Instant::now(),
            "" if quiet.elapsed() < Duration::from_secs(10) => {}
            _ => return Ok(false),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Write an answer for a goal run's open question: `run`, or the newest
/// running goal run with one open.
pub fn write(store: &Store, run: Option<&str>, answer: &str) -> Result<String> {
    let found: Option<(String, String, String)> = match run {
        Some(r) => store
            .conn
            .query_row(
                "SELECT id, ask, ask_part FROM goal_runs WHERE id=?1",
                [r],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional(),
        None => store
            .conn
            .query_row(
                "SELECT id, ask, ask_part FROM goal_runs WHERE status='running' AND ask IN ('asking','paused')
                 ORDER BY at DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional(),
    }
    .map_err(st)?;
    let Some((id, ask, part)) = found else {
        return Err(Error::usage(
            "no goal run is waiting for an answer (`ktb status` shows one when it is)",
        ));
    };
    let valid = match ask.as_str() {
        "asking" => ASKING,
        "paused" => PAUSED,
        _ => {
            return Err(Error::usage(format!(
                "goal run {id} is not waiting for an answer"
            )));
        }
    };
    if !valid.contains(&answer) {
        return Err(Error::usage(format!(
            "goal run {id} is {ask} on {part}: answer {}",
            valid.join(", ")
        )));
    }
    store
        .conn
        .execute(
            "UPDATE goal_runs SET answer=?2 WHERE id=?1",
            params![id, answer],
        )
        .map_err(st)?;
    Ok(format!("{id}: {answer} for {part}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A file store in a fresh temp folder, with goal run `run-a` asking
    /// about `int-bbbbbb`.
    fn asking_store(name: &str) -> (Store, Rm) {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-cap-{name}-{}-{}",
            std::process::id(),
            ktesio_model::new_id("t")
        ));
        let rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(&dir).unwrap();
        s.conn
            .execute(
                "INSERT INTO goal_runs(id, goal, at, max_usd, max_tokens, status, ask, ask_part)
                 VALUES('run-a', 'int-aaaaaa', 0, 1, 0, 'running', 'asking', 'int-bbbbbb')",
                [],
            )
            .unwrap();
        (s, rm)
    }

    /// int-xnc5a1#ac4: a nested run stops waiting for a cap answer once
    /// the goal run's `ktb` has died (its lock is free), though the
    /// question still says asking, yet takes a keep it finds first.
    #[test]
    fn wait_kept_ends_when_the_goal_run_died() {
        let (s, rm) = asking_store("dead");
        let lock = ktesio_guard::goal_lock(&rm.0.join(".ktesio/cache"), "run-a");
        drop(
            ktesio_model::lock_file(&lock, Duration::ZERO)
                .unwrap()
                .unwrap(),
        );
        let t0 = Instant::now();
        assert!(!wait_kept(&s, "run-a", "int-bbbbbb").unwrap());
        assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
        keep(&s, "run-a", "int-bbbbbb").unwrap();
        assert!(wait_kept(&s, "run-a", "int-bbbbbb").unwrap());
    }

    /// int-xnc5a1#ac4: a paused question waits for as long as the goal
    /// run lives, so a continue after a long inspection still lets the
    /// nested run go on.
    #[test]
    fn wait_kept_waits_out_a_live_pause() {
        let (s, rm) = asking_store("paused");
        let cache = rm.0.join(".ktesio/cache");
        let held =
            ktesio_model::lock_file(&ktesio_guard::goal_lock(&cache, "run-a"), Duration::ZERO)
                .unwrap()
                .unwrap();
        set(&s, "run-a", "paused", None).unwrap();
        let db = s.path.clone();
        let answer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            let c = ktesio_store::rusqlite::Connection::open(db).unwrap();
            c.busy_timeout(Duration::from_secs(5)).unwrap();
            c.execute("UPDATE goal_runs SET ask='kept' WHERE id='run-a'", [])
                .unwrap();
        });
        let t0 = Instant::now();
        assert!(wait_kept(&s, "run-a", "int-bbbbbb").unwrap());
        assert!(t0.elapsed() >= Duration::from_millis(1500));
        answer.join().unwrap();
        drop(held);
    }

    /// int-ctxn13#ac1: STOP and CONT reach the session's group and the
    /// listed agent groups, never what `1`, `0`, `-1` or a word would.
    #[cfg(unix)]
    #[test]
    fn stop_and_continue_skip_what_would_reach_beyond_the_agents() {
        let dir = std::env::temp_dir().join(format!("ktesio-cap-pids-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let pids = dir.join("run.pids");
        let me = std::process::id();
        let mut agent = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let other = agent.id();
        std::fs::write(&pids, format!("1 5\n0 5\n-1 5\nabc\n{other}\n")).unwrap();
        ktesio_model::signal::list(&pids, me);
        ktesio_model::signal::list(&pids, other);
        let found = groups(4242, &pids);
        let _ = agent.kill();
        let _ = agent.wait();
        assert_eq!(found, [4242, other]);
        assert_eq!(groups(4242, &dir.join("none.pids")), [4242]);
    }
}
