//! Self-update. `ktb update --dry-run` asks for the latest version;
//! `ktb update` installs it the way `ktb` was installed.
//!
//! The automatic check costs agents nothing: it runs only when stdout and
//! stderr are both terminals and no host is driving `ktb`, at most once a
//! day, in a detached child, so no command waits on the network. The
//! latest version comes from the crates.io sparse index, a static file on
//! a CDN that every release reaches after its GitHub release.

use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use ktesio_model::{Error, Result, VERSION};
use serde::Serialize;

const DAY: u64 = 86_400;
const INDEX_PATH: &str = "kt/es/ktesio-build";
/// Hidden command the background check runs as.
pub const BG: &str = "__update-check";

fn index_url() -> String {
    let base = std::env::var("KTESIO_INDEX_ENDPOINT")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://index.crates.io".into());
    format!("{}/{INDEX_PATH}", base.trim_end_matches('/'))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn set(k: &str) -> bool {
    std::env::var_os(k).is_some_and(|v| !v.is_empty() && v != "0")
}

/// `$KTESIO_HOME/update` or `update` in the user cache folder, next to the
/// embedding models.
fn cache_file() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("KTESIO_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(h).join("update"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x).join("ktesio/update"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    let home = PathBuf::from(home);
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Caches/ktesio/update")
    } else {
        home.join(".cache/ktesio/update")
    })
}

/// What the cache remembers: when the index was last asked, its answer,
/// and when the user was last told.
#[derive(Default, Debug, PartialEq)]
struct Cache {
    checked: u64,
    latest: String,
    noted: u64,
}

impl Cache {
    fn parse(s: &str) -> Cache {
        let mut c = Cache::default();
        for l in s.lines() {
            match l.split_once(' ') {
                Some(("checked", v)) => c.checked = v.parse().unwrap_or(0),
                Some(("latest", v)) => c.latest = v.to_string(),
                Some(("noted", v)) => c.noted = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        c
    }
    fn load(p: &Path) -> Cache {
        fs::read_to_string(p)
            .map(|s| Cache::parse(&s))
            .unwrap_or_default()
    }
    fn save(&self, p: &Path) {
        let body = format!(
            "checked {}\nlatest {}\nnoted {}\n",
            self.checked, self.latest, self.noted
        );
        let tmp = p.with_extension(format!("{}", std::process::id()));
        let ok = p.parent().is_some_and(|d| fs::create_dir_all(d).is_ok())
            && fs::write(&tmp, body).is_ok()
            && fs::rename(&tmp, p).is_ok();
        if !ok {
            let _ = fs::remove_file(&tmp);
        }
    }
}

/// A version as `major.minor.patch[-pre]`, ordered by semver precedence.
#[derive(Debug, PartialEq, Eq)]
struct Ver<'a> {
    num: [u64; 3],
    pre: Option<&'a str>,
}

fn ver(s: &str) -> Option<Ver<'_>> {
    let s = s.trim().trim_start_matches('v');
    let s = s.split_once('+').map_or(s, |(v, _)| v);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut it = core.split('.').map(|n| n.parse::<u64>().ok());
    let num = [it.next()??, it.next()??, it.next()??];
    if it.next().is_some() {
        return None;
    }
    Some(Ver { num, pre })
}

impl Ord for Ver<'_> {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        self.num.cmp(&o.num).then_with(|| match (self.pre, o.pre) {
            (None, None) => Equal,
            (None, Some(_)) => Greater,
            (Some(_), None) => Less,
            (Some(a), Some(b)) => {
                let (mut x, mut y) = (a.split('.'), b.split('.'));
                loop {
                    match (x.next(), y.next()) {
                        (None, None) => return Equal,
                        (None, Some(_)) => return Less,
                        (Some(_), None) => return Greater,
                        (Some(p), Some(q)) => {
                            let c = match (p.parse::<u64>(), q.parse::<u64>()) {
                                (Ok(m), Ok(n)) => m.cmp(&n),
                                (Ok(_), Err(_)) => Less,
                                (Err(_), Ok(_)) => Greater,
                                _ => p.cmp(q),
                            };
                            if c != Equal {
                                return c;
                            }
                        }
                    }
                }
            }
        })
    }
}

impl PartialOrd for Ver<'_> {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// True when `latest` is newer than `current`.
fn newer(latest: &str, current: &str) -> bool {
    matches!((ver(latest), ver(current)), (Some(l), Some(c)) if l > c)
}

/// The newest version in a sparse index file that isn't yanked. Pre-releases
/// count only for someone already on one.
fn latest_in(index: &str, current: &str) -> Option<String> {
    let pre_ok = ver(current).is_some_and(|v| v.pre.is_some());
    index
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["yanked"].as_bool() != Some(true))
        .filter_map(|v| v["vers"].as_str().map(str::to_string))
        .filter(|s| ver(s).is_some_and(|v| pre_ok || v.pre.is_none()))
        .max_by(|a, b| ver(a).cmp(&ver(b)))
}

fn curl(url: &str, out: Option<&Path>, timeout_s: u32) -> Result<Vec<u8>> {
    let mut c = Command::new("curl");
    c.args([
        "-fsSL",
        "--retry",
        "2",
        "--connect-timeout",
        "10",
        "--max-time",
    ])
    .arg(timeout_s.to_string())
    .stdin(Stdio::null())
    .stderr(Stdio::piped());
    if let Some(p) = out {
        c.arg("-o").arg(p);
    }
    let o = c
        .arg(url)
        .output()
        .map_err(|e| Error::env(format!("curl not available: {e}")))?;
    if !o.status.success() {
        let msg = String::from_utf8_lossy(&o.stderr);
        return Err(Error::env(format!("fetch {url}: {}", msg.trim())));
    }
    Ok(o.stdout)
}

/// Ask the index now. Records the answer in the cache.
fn fetch_latest() -> Result<String> {
    let body = curl(&index_url(), None, 20)?;
    let latest = latest_in(&String::from_utf8_lossy(&body), VERSION)
        .ok_or_else(|| Error::env("the crates.io index lists no ktesio-build version"))?;
    if let Some(p) = cache_file() {
        let mut c = Cache::load(&p);
        c.checked = now();
        c.latest = latest.clone();
        c.save(&p);
    }
    Ok(latest)
}

/// The background child: refresh the cache, print nothing.
pub fn background() -> u8 {
    let _ = fetch_latest();
    0
}

/// Whether this run may look at the cache at all. Cheap checks first.
fn interactive(cmd: &str) -> bool {
    !matches!(cmd, "mcp" | "update" | BG)
        && std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
        && !set("KTESIO_NO_UPDATE_CHECK")
        && !set("CI")
        && ktesio_hosts::Env::from_process().active().is_none()
}

/// Called after every command. For a person at a terminal: tell them, once
/// a day, that a newer `ktb` is out, and refresh a stale cache in the
/// background. Never waits, never fails the command.
pub fn notice(cmd: &str) {
    if !interactive(cmd) {
        return;
    }
    let Some(p) = cache_file() else { return };
    let mut c = Cache::load(&p);
    let t = now();
    let mut dirty = false;
    if newer(&c.latest, VERSION) && t.saturating_sub(c.noted) >= DAY {
        let _ = writeln!(
            std::io::stderr(),
            "ktb {} is out (you have {VERSION}). Run `ktb update`.",
            c.latest
        );
        c.noted = t;
        dirty = true;
    }
    // A clock that went backwards counts as stale too.
    if t.saturating_sub(c.checked) >= DAY || c.checked > t {
        // Stamp first, so runs in the next minute don't each start a check.
        c.checked = t;
        dirty = true;
        spawn_check();
    }
    if dirty {
        c.save(&p);
    }
}

fn spawn_check() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut c = Command::new(exe);
    c.arg(BG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // Not waited on: the child outlives this process and writes the cache.
    let _ = c.spawn();
}

#[derive(Serialize)]
pub struct CheckOut {
    pub current: &'static str,
    pub latest: String,
    pub update: bool,
}

/// `ktb update --dry-run`.
pub fn check() -> Result<CheckOut> {
    let latest = fetch_latest()?;
    Ok(CheckOut {
        current: VERSION,
        update: newer(&latest, VERSION),
        latest,
    })
}

pub fn human_check(o: &CheckOut) -> String {
    if o.update {
        format!(
            "ktb {} is out (you have {}). Run `ktb update`.\n",
            o.latest, o.current
        )
    } else {
        format!("ktb {} is the latest\n", o.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_by_semver() {
        assert!(newer("0.1.0", "0.0.1"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "1.0.0-rc.2"));
        assert!(newer("1.0.0-rc.10", "1.0.0-rc.2"));
        assert!(newer("1.0.0-rc.1", "1.0.0-beta"));
        assert!(!newer("0.0.1", "0.0.1"));
        assert!(!newer("0.0.1", "0.1.0"));
        assert!(!newer("", "0.0.1"));
        assert!(!newer("junk", "0.0.1"));
        assert!(!newer("1.2", "0.0.1"));
        assert_eq!(ver("v1.2.3+build").unwrap().num, [1, 2, 3]);
    }

    #[test]
    fn latest_skips_yanked_and_prereleases() {
        let idx = r#"{"name":"ktesio-build","vers":"0.0.1","yanked":false}
{"name":"ktesio-build","vers":"0.2.0","yanked":true}
{"name":"ktesio-build","vers":"0.1.0","yanked":false}
{"name":"ktesio-build","vers":"0.3.0-rc.1","yanked":false}
not json
"#;
        assert_eq!(latest_in(idx, "0.0.1").as_deref(), Some("0.1.0"));
        assert_eq!(latest_in(idx, "0.1.0-rc.1").as_deref(), Some("0.3.0-rc.1"));
        assert_eq!(latest_in("", "0.0.1"), None);
    }

    #[test]
    fn cache_round_trips() {
        let c = Cache {
            checked: 5,
            latest: "0.2.0".into(),
            noted: 7,
        };
        let s = format!(
            "checked {}\nlatest {}\nnoted {}\n",
            c.checked, c.latest, c.noted
        );
        assert_eq!(Cache::parse(&s), c);
        assert_eq!(Cache::parse("garbage"), Cache::default());
    }
}
