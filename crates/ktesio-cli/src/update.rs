//! Self-update. `ktb update --dry-run` says what is newer and how it would
//! install; `ktb update` installs it the way `ktb` was installed: brew,
//! cargo, or by replacing a release binary in place. A `ktb` that mise
//! installed is left to mise: its version is a pin in a config file.
//!
//! When the running version was yanked, the newest one that was not takes
//! its place, also when it is older. Homebrew and mise have no way back that
//! `ktb` could run, so they get the steps.
//!
//! The automatic check costs agents nothing: it runs only when stdout and
//! stderr are both terminals and no host is driving `ktb`, at most once a
//! day, in a detached child, so no command waits on the network. The
//! latest version comes from the crates.io sparse index, a static file on
//! a CDN that every release reaches after its GitHub release.
//!
//! Inside a Ktesio Build repo, `ktb update` asks the current binary's
//! `init --dry-run` whether the installed skills and agents match it, and
//! says to run `ktb init` when they don't: those files are tracked, so they
//! change where the person commits, not wherever ktb happened to run.
//! `ktb update --init` runs that `init` for them.

use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ktesio_hosts::NoAnswer;
use ktesio_model::{Config, Error, Repo, Result, VERSION, newer, ver};
use serde::Serialize;

const DAY: u64 = 86_400;
const INDEX_PATH: &str = "kt/es/ktesio-build";
/// How long a newly installed ktb may take to say its version: the first run
/// of a new file may be scanned first.
const PROBE: Duration = Duration::from_secs(10);
/// How old a folder `.ktb-update-<pid>` is before it counts as a killed
/// update's. A live one changes its folder at each download, and the longest
/// of those takes under 20 minutes.
const LEFT: Duration = Duration::from_secs(3600);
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

/// User cache folder (`$KTESIO_HOME` or platform cache dir).
pub(crate) fn cache_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("KTESIO_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(h));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x).join("ktesio"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    let home = PathBuf::from(home);
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Caches/ktesio")
    } else {
        home.join(".cache/ktesio")
    })
}

/// `$KTESIO_HOME/update` or `update` in the user cache folder, next to the
/// embedding models.
fn cache_file() -> Option<PathBuf> {
    cache_dir().map(|d| d.join("update"))
}

/// What the cache remembers: when the index was last asked, its answer,
/// when the user was last told, and the version that asked if it was yanked.
#[derive(Default, Debug, PartialEq)]
struct Cache {
    checked: u64,
    latest: String,
    noted: u64,
    yanked: String,
}

impl Cache {
    fn parse(s: &str) -> Cache {
        let mut c = Cache::default();
        for l in s.lines() {
            match l.split_once(' ') {
                Some(("checked", v)) => c.checked = v.parse().unwrap_or(0),
                Some(("latest", v)) => c.latest = v.to_string(),
                Some(("noted", v)) => c.noted = v.parse().unwrap_or(0),
                Some(("yanked", v)) => c.yanked = v.to_string(),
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
    fn save(&self, p: &Path) -> bool {
        let mut body = format!(
            "checked {}\nlatest {}\nnoted {}\n",
            self.checked, self.latest, self.noted
        );
        if !self.yanked.is_empty() {
            body.push_str(&format!("yanked {}\n", self.yanked));
        }
        let tmp = p.with_extension(format!("{}", std::process::id()));
        let ok = p.parent().is_some_and(|d| fs::create_dir_all(d).is_ok())
            && fs::write(&tmp, body).is_ok()
            && fs::rename(&tmp, p).is_ok();
        if !ok {
            let _ = fs::remove_file(&tmp);
        }
        ok
    }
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

/// The versions the sparse index file says were yanked.
fn yanked_in(index: &str) -> Vec<String> {
    index
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|e| e["yanked"] == true)
        .filter_map(|e| e["vers"].as_str().map(str::to_string))
        .collect()
}

/// Fetch `url`. A try may take `timeout_s`, ends early once it stalls, and is
/// not repeated when that time is up.
fn curl(url: &str, out: Option<&Path>, timeout_s: u32) -> Result<Vec<u8>> {
    let secs = timeout_s.to_string();
    let mut c = Command::new("curl");
    // https only (file:// for local mirrors and tests), on redirects too.
    c.args([
        "--proto",
        "=https,file",
        "--proto-redir",
        "=https",
        "--max-filesize",
        "200M",
        "-fsSL",
        "--retry",
        "2",
        "--connect-timeout",
        "10",
        "--max-time",
        &secs,
        "--retry-max-time",
        &secs,
        "--speed-limit",
        "1024",
        "--speed-time",
        "30",
    ])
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

/// Ask the index now: the latest version, and the yanked ones. Records the
/// answer in the cache.
fn fetch_latest() -> Result<(String, Vec<String>)> {
    let body = curl(&index_url(), None, 20)?;
    let index = String::from_utf8_lossy(&body);
    let latest = latest_in(&index, VERSION)
        .ok_or_else(|| Error::env("the crates.io index lists no ktesio-build version"))?;
    let yanked = yanked_in(&index);
    if let Some(p) = cache_file() {
        let mut c = Cache::load(&p);
        c.checked = now();
        c.latest = latest.clone();
        c.yanked = if yanked.iter().any(|v| v == VERSION) {
            VERSION.into()
        } else {
            String::new()
        };
        c.save(&p);
    }
    Ok((latest, yanked))
}

/// The latest version the last check found, from the cache only: no
/// network. None before the first check.
pub fn cached_latest() -> Option<String> {
    let c = Cache::load(&cache_file()?);
    ver(&c.latest).is_some().then_some(c.latest)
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

/// The once-a-day line. Nothing for a ktb that mise installed: its version
/// is a pin someone chose, and `ktb update` would not move it.
fn out_line(latest: &str, m: Option<Method>) -> Option<String> {
    (m != Some(Method::Mise))
        .then(|| format!("ktb {latest} is out (you have {VERSION}). Run `ktb update`."))
}

/// The once-a-day line of a withdrawn version, whichever way `latest` is.
fn withdrawn_line(latest: &str, m: Option<Method>) -> String {
    let how = match m {
        _ if newer(latest, VERSION) => "to go to",
        Some(m) if !m.goes_back() => "for the steps back to",
        _ => "to go back to",
    };
    format!("ktb {VERSION} was withdrawn. Run `ktb update` {how} {latest}.")
}

/// Called after every command. For a person at a terminal: tell them, once
/// a day, that a newer `ktb` is out or that theirs was withdrawn, and refresh
/// a stale cache in the background. Never waits, never fails the command.
pub fn notice(cmd: &str) {
    if !interactive(cmd) {
        return;
    }
    let Some(p) = cache_file() else { return };
    let mut c = Cache::load(&p);
    let t = now();
    let mut dirty = false;
    let withdrawn = c.yanked == VERSION && ver(&c.latest).is_some() && c.latest != VERSION;
    if (withdrawn || newer(&c.latest, VERSION)) && t.saturating_sub(c.noted) >= DAY {
        let m = std::env::current_exe().ok().map(|e| {
            let e = e.canonicalize().unwrap_or(e);
            method(&e, cargo_bin().as_deref(), mise_installs().as_deref())
        });
        let line = if withdrawn {
            // A pin someone chose is told too: it is the version that is bad.
            Some(withdrawn_line(&c.latest, m))
        } else {
            out_line(&c.latest, m)
        };
        if let Some(line) = line {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
        c.noted = t;
        dirty = true;
    }
    // A clock that went backwards counts as stale too.
    let stale = t.saturating_sub(c.checked) >= DAY || c.checked > t;
    if stale {
        c.checked = t;
    }
    // Stamp before spawning, so runs in the next minute don't each start a
    // check; and never spawn when the stamp can't be kept.
    if (dirty || stale) && c.save(&p) && stale {
        spawn_check();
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
    // Its own process group, so closing the terminal (SIGHUP to the
    // foreground group on Linux) or Ctrl-C right after the command doesn't
    // kill the check before it writes the cache.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    // Not waited on: the child outlives this process and writes the cache.
    let _ = c.spawn();
}

/// How this `ktb` was installed, from where the running binary lives.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Brew,
    Cargo,
    Mise,
    Source,
    Binary,
}

impl Method {
    /// Whether `ktb update` can install an older version itself. For the
    /// others it prints the steps.
    fn goes_back(self) -> bool {
        matches!(self, Method::Binary | Method::Cargo)
    }
}

fn file_name(p: Option<&Path>) -> Option<&str> {
    p?.file_name()?.to_str()
}

fn method(exe: &Path, cargo_bin: Option<&Path>, mise: Option<&Path>) -> Method {
    let name = file_name;
    let parent = exe.parent();
    // mise keeps each tool in `<data dir>/installs/<tool>/<version>/`.
    let in_mise = mise.is_some_and(|d| exe.starts_with(d))
        || exe
            .ancestors()
            .any(|d| name(Some(d)) == Some("installs") && name(d.parent()) == Some("mise"));
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        Method::Brew
    } else if in_mise {
        Method::Mise
    } else if cargo_bin.is_some_and(|b| parent == Some(b)) {
        Method::Cargo
    } else if matches!(name(parent), Some("debug" | "release"))
        && (name(parent.and_then(Path::parent)) == Some("target")
            || name(parent.and_then(Path::parent).and_then(Path::parent)) == Some("target"))
    {
        Method::Source
    } else {
        Method::Binary
    }
}

/// Whether the binary at canonical path `exe` is one mise installed.
pub fn from_mise(exe: &Path) -> bool {
    method(exe, None, mise_installs().as_deref()) == Method::Mise
}

/// `$MISE_DATA_DIR/installs`, when mise's data folder was moved; the
/// default folders are found by their names.
fn mise_installs() -> Option<PathBuf> {
    let dir = std::env::var_os("MISE_DATA_DIR").filter(|v| !v.is_empty())?;
    let dir = PathBuf::from(dir).join("installs");
    Some(dir.canonicalize().unwrap_or(dir))
}

fn cargo_bin() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let h = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Some(PathBuf::from(h).join(".cargo"))
        })?;
    let bin = home.join("bin");
    Some(bin.canonicalize().unwrap_or(bin))
}

/// The release archive name for this platform, as release.yml builds it.
fn target() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        _ => return None,
    })
}

fn releases_url() -> String {
    std::env::var("KTESIO_RELEASES_ENDPOINT")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/download").into())
        .trim_end_matches('/')
        .to_string()
}

fn attestations_url() -> Option<String> {
    if let Ok(v) = std::env::var("KTESIO_ATTESTATIONS_ENDPOINT") {
        let v = v.trim().trim_end_matches('/');
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    if std::env::var("KTESIO_RELEASES_ENDPOINT")
        .ok()
        .is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    Some("https://api.github.com/repos/Ktesio/build/attestations".into())
}

fn has_explicit_provenance_root() -> bool {
    std::env::var("KTESIO_PROVENANCE_ROOT")
        .ok()
        .is_some_and(|v| !v.is_empty())
}

fn load_trusted_roots() -> Result<crate::provenance::TrustedRoots> {
    if let Ok(path) = std::env::var("KTESIO_PROVENANCE_ROOT")
        && !path.is_empty()
    {
        let text = fs::read_to_string(&path).map_err(|e| {
            Error::env(format!(
                "could not read trusted root {path}: {e}; installed nothing. \
                 The installed ktb and repository were left unchanged"
            ))
        })?;
        return crate::provenance::parse_trusted_roots(&text).map_err(|e| {
            Error::env(format!(
                "invalid trusted root {path}: {e}; installed nothing. \
                 The installed ktb and repository were left unchanged"
            ))
        });
    }
    if let Some(cached) = crate::tuf::cached_trusted_root_path()
        && fs::symlink_metadata(&cached).is_ok_and(|m| m.is_file())
        && let Ok(text) = fs::read_to_string(&cached)
        && let Ok(roots) = crate::provenance::parse_trusted_roots(&text)
    {
        return Ok(roots);
    }
    crate::provenance::embedded_roots()
}

/// `ktb update --refresh-roots`: verify signed TUF root/targets chains and
/// update cached Sigstore trusted roots.
pub fn refresh_roots() -> Result<crate::tuf::RefreshOut> {
    crate::tuf::refresh()
}

pub fn human_refresh(o: &crate::tuf::RefreshOut) -> String {
    format!(
        "refreshed Sigstore trusted roots from {} (root v{}, targets v{}, sha256 {})\nwritten to {}\n",
        o.repo,
        o.root_version,
        o.targets_version,
        &o.target_sha256[..12.min(o.target_sha256.len())],
        o.path
    )
}

fn fetch_provenance(base: &str, archive: &str, digest: &str) -> Result<Vec<u8>> {
    match curl(&format!("{base}/provenance.jsonl"), None, 60) {
        Ok(bytes) => Ok(bytes),
        Err(sidecar_err) => {
            if let Some(api) = attestations_url() {
                if let Ok(bytes) = curl(&format!("{api}/sha256:{digest}"), None, 60) {
                    return Ok(bytes);
                }
            }
            Err(Error::env(format!(
                "release provenance for {archive} is unavailable ({sidecar_err}); installed nothing. \
                 The installed ktb and repository were left unchanged. \
                 Retry later, verify manually with `gh attestation verify`, or update through Homebrew, Cargo or mise"
            )))
        }
    }
}

#[derive(Serialize)]
pub struct UpdateOut {
    pub current: &'static str,
    /// The newest version that was not yanked.
    pub latest: String,
    /// `latest` should take this one's place: it is newer, or this one was
    /// yanked.
    pub update: bool,
    /// This version was yanked: `latest` may be older.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
    pub method: Method,
    pub exe: String,
    /// What `ktb update` runs, or did.
    pub command: String,
    /// This run installed it.
    pub updated: bool,
    /// What going back to an older version may need next.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<RepoOut>,
}

/// What `ktb update` found in the repo it ran in, or with `--init` did there.
#[derive(Serialize)]
pub struct RepoOut {
    pub root: String,
    /// The installed skills and agents didn't match the ktb that started
    /// this run or the one it installed, or the stamp named an older ktb.
    pub stale: bool,
    /// Files `init` created, updated or removed; without `--init`, or with
    /// `--dry-run`, the ones it would.
    pub changed: usize,
    /// Those files, as `init` names them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// All skipped steps, including deliberate deletions and manual edits.
    pub skipped: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skips: Vec<Skip>,
    /// The command that writes `files`, when this run left them: `ktb init`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next: String,
    /// Why the repo was not checked or refreshed; the update itself still
    /// counts.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Serialize)]
struct Skip {
    path: String,
    note: String,
}

/// The binary an upgrade leaves behind. Brew removes the old
/// `Cellar/ktb/<version>/bin/ktb`; `<prefix>/bin/ktb` is the stable link.
fn installed_exe(exe: &Path, m: Method) -> PathBuf {
    if m == Method::Brew {
        let mut prefix = PathBuf::new();
        for c in exe.components() {
            if c.as_os_str() == "Cellar" {
                return prefix.join("bin").join(exe.file_name().unwrap_or_default());
            }
            prefix.push(c);
        }
    }
    exe.to_path_buf()
}

/// Whether what the installed ktb says holds `latest`. `ktb --version`
/// prints one version. With `listed`, `said` is `brew list --versions ktb`,
/// which lists every version still in the Cellar and keeps the old ones
/// when cleanup is off (`HOMEBREW_NO_INSTALL_CLEANUP`), as in
/// `ktb 0.0.33 0.0.34`; a formula revision shows as `0.0.34_1`.
fn has_latest(said: &str, latest: &str, listed: bool) -> bool {
    if !listed {
        return said == format!("ktb {latest}");
    }
    let mut words = said.split_whitespace();
    words.next() == Some("ktb")
        && words.any(|v| {
            v.strip_prefix(latest)
                .is_some_and(|rest| rest.is_empty() || is_revision(rest))
        })
}

/// A Homebrew formula revision suffix: `_` and digits.
fn is_revision(s: &str) -> bool {
    s.strip_prefix('_')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Run `<exe> init --host <hosts> --json` in `root` and count its steps;
/// with `dry`, as `init --dry-run`, which writes nothing. Without `init`
/// (no `--init`), name the command that writes them.
fn refresh(exe: &Path, latest: &str, yanked: &[String], r: &mut RepoOut, dry: bool, init: bool) {
    let root = PathBuf::from(&r.root);
    if let Err(e) = try_refresh(&root, exe, latest, yanked, r, dry) {
        r.error = one_line(&e);
    }
    r.stale |= r.changed > 0;
    if !init && r.changed > 0 {
        r.next = "ktb init".into();
    }
}

/// One printable line: the text may quote a file of the repo.
fn one_line(s: &str) -> String {
    let l = s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    l.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

/// [`run_init`], and what to do when the files are from a ktb newer than
/// `latest`, whose `init` then refuses them. From a withdrawn one they go
/// with it: `ktb update --init` sets its stamp aside, which is what `init`
/// tells a person to do.
fn try_refresh(
    root: &Path,
    exe: &Path,
    latest: &str,
    yanked: &[String],
    r: &mut RepoOut,
    dry: bool,
) -> std::result::Result<(), String> {
    // Under sudo the files would be root's, and a repo's links could aim
    // root's writes anywhere. A dry run writes nothing.
    if !dry && set("SUDO_UID") {
        return Err("ktb is running under sudo; run `ktb init` as yourself".into());
    }
    let text = ktesio_model::stamp_text(root);
    let by = text.split_whitespace().next().unwrap_or("");
    if !newer(by, latest) {
        return run_init(root, exe, r, dry);
    }
    let gone = yanked.iter().any(|v| v == by);
    // Another version's files: this ktb's `init` would only refuse them and
    // name `ktb update`. One just installed is asked, as its files may be
    // the same ones.
    if !matches!(
        ktesio_hosts::stale(root),
        Some(ktesio_hosts::Stale::Newer(_))
    ) {
        match run_init(root, exe, r, dry) {
            Err(e) if e.contains(ktesio_hosts::STAMP_FILE) => {}
            out => return out,
        }
    }
    if !gone || dry {
        let why = if gone {
            "which was withdrawn".to_string()
        } else {
            format!("newer than the latest release ({latest})")
        };
        return Err(format!(
            "they are from ktb {by}, {why}; to install this ktb's, delete {} and run `ktb init`",
            ktesio_hosts::STAMP_FILE
        ));
    }
    let stamp = root.join(ktesio_hosts::STAMP_FILE);
    // Only use a directory we made. A previous backup may still be needed.
    let dir = format!(".ktesio/.ktb-stamp-{}", std::process::id());
    let backup = format!("{dir}/installed");
    let aside = root.join(&backup);
    fs::create_dir(root.join(&dir)).map_err(|e| format!("cannot create {dir}: {e}"))?;
    let out = match fs::rename(&stamp, &aside) {
        Err(e) => Err(format!(
            "cannot set aside {}: {e}",
            ktesio_hosts::STAMP_FILE
        )),
        Ok(()) => match run_init(root, exe, r, dry) {
            Ok(()) => {
                fs::remove_file(&aside).map_err(|e| format!("cannot remove {backup}: {e}"))?;
                Ok(())
            }
            Err(init) => {
                fs::rename(&aside, &stamp).map_err(|e| {
                    format!("cannot restore from {backup}: {e}. {}", one_line(&init))
                })?;
                Err(init)
            }
        },
    };
    if let Err(e) = fs::remove_dir(root.join(&dir)) {
        let cleanup = format!("cannot remove {dir}: {e}");
        return Err(match out {
            Ok(()) => cleanup,
            Err(err) => format!("{cleanup}. {}", one_line(&err)),
        });
    }
    out
}

/// Run `exe`'s `init` for the hosts of `root`'s config, and count its steps.
fn run_init(
    root: &Path,
    exe: &Path,
    r: &mut RepoOut,
    dry: bool,
) -> std::result::Result<(), String> {
    let cfg = Config::load(root).map_err(|e| e.to_string())?;
    let hosts: Vec<&str> = cfg
        .tiers
        .keys()
        .map(String::as_str)
        .filter(|h| ktesio_hosts::Host::parse(h).is_some())
        .collect();
    if hosts.is_empty() {
        return Err("ktesio.toml names no host; run `ktb init --host <host>`".into());
    }
    let o = Command::new(exe)
        .args(["init", "--host", &hosts.join(","), "--json"])
        .args(dry.then_some("--dry-run"))
        .env(ktesio_hosts::REFRESH_ENV, "1")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    if !o.status.success() {
        let err = one_line(&String::from_utf8_lossy(&o.stderr));
        return Err(if err.is_empty() {
            format!("`ktb init` exited with {}", o.status)
        } else {
            err
        });
    }
    let v: serde_json::Value =
        serde_json::from_slice(&o.stdout).map_err(|_| "`ktb init` printed no JSON".to_string())?;
    let steps = v["steps"]
        .as_array()
        .ok_or_else(|| "`ktb init` printed no steps".to_string())?;
    for st in steps {
        match st["state"].as_str() {
            Some("created" | "updated" | "removed") => {
                r.changed += 1;
                r.files.extend(st["path"].as_str().map(one_line));
            }
            Some("skipped") => r.skips.push(Skip {
                path: st["path"].as_str().unwrap_or_default().into(),
                note: st["note"].as_str().unwrap_or_default().into(),
            }),
            _ => {}
        }
    }
    r.skipped = r.skips.len();
    Ok(())
}

/// The package manager command for brew and cargo installs, as argv.
fn argv(m: Method, latest: &str) -> Vec<String> {
    let v: &[&str] = match m {
        Method::Brew => &["brew", "upgrade", "ktb"],
        Method::Cargo => &["cargo", "install", "--locked"],
        _ => &[],
    };
    let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    if m == Method::Cargo {
        v.push(format!("ktesio-build@{latest}"));
    }
    v
}

/// The way to `latest`, for a person; `back` when it is older.
fn command_for(m: Method, latest: &str, exe: &Path, back: bool) -> String {
    match m {
        // `brew upgrade` leaves an install newer than the formula alone.
        Method::Brew if back => format!(
            "`brew update`, and once `brew info ktesio/tap/ktb` names {latest}, `brew uninstall --force ktb && brew install ktesio/tap/ktb`"
        ),
        Method::Brew | Method::Cargo => argv(m, latest).join(" "),
        // `git pull` would build main, which may be the withdrawn version.
        Method::Source if back => format!(
            "`git fetch --tags && git checkout v{latest}` in the checkout it was built from, then `cargo install --locked --path crates/ktesio-cli`"
        ),
        Method::Source => "git pull && cargo install --path crates/ktesio-cli".into(),
        // The tool's key depends on the mise backend that installed it.
        Method::Mise => format!(
            "set its version to {latest} in the mise config that pins it (in mise.toml: \"github:Ktesio/build\" = \"{latest}\"), then run `mise install`"
        ),
        Method::Binary => format!(
            "replace {} with the v{latest} release binary",
            exe.display()
        ),
    }
}

/// Remove what earlier updates left beside the binary: the folder of one
/// that was killed, and on Windows the replaced binaries, as far as no
/// session still runs them.
fn sweep(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if cfg!(windows) && is_old_exe(name) {
            let _ = fs::remove_file(e.path());
        } else if let Some(pid) = name.strip_prefix(TMP)
            && !pid.is_empty()
            && pid.bytes().all(|b| b.is_ascii_digit())
            // Not through a link: this is its own metadata.
            && let Ok(m) = e.metadata()
            && m.is_dir()
            && m.modified()
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > LEFT))
        {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// `ktb update [--dry-run] [--init]`. Never prompts: typing it is the
/// consent to replace the binary. The repo's files are tracked, so only
/// `--init` writes them; otherwise their state is reported.
pub fn run(dry: bool, init: bool, cwd: &Path) -> Result<UpdateOut> {
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let m = method(&exe, cargo_bin().as_deref(), mise_installs().as_deref());
    if !dry
        && m == Method::Binary
        && let Some(dir) = exe.parent()
    {
        sweep(dir);
    }
    let (latest, yanked) = fetch_latest()?;
    let withdrawn = yanked.iter().any(|v| v == VERSION);
    let back = withdrawn && newer(VERSION, &latest);
    let mut out = UpdateOut {
        current: VERSION,
        update: withdrawn || newer(&latest, VERSION),
        withdrawn,
        method: m,
        exe: exe.display().to_string(),
        command: command_for(m, &latest, &exe, back),
        note: if back {
            format!(
                "ktb {latest} may refuse an index that ktb {VERSION} wrote: where it does, run `ktb sync --full`. \
                 It also refuses to replace skills and agents that ktb {VERSION} installed: in a repo where {} names that version, delete the file, run `ktb init` and commit",
                ktesio_hosts::STAMP_FILE
            )
        } else {
            String::new()
        },
        latest,
        updated: false,
        repo: None,
    };
    let mut repo = Repo::discover(cwd).ok().map(|r| {
        let root = r.root;
        let link = ktesio_model::link_out(&root, ktesio_hosts::STAMP_FILE);
        RepoOut {
            stale: link.is_none() && ktesio_hosts::stamp_due(&root),
            root: root.display().to_string(),
            changed: 0,
            files: Vec::new(),
            skipped: 0,
            skips: Vec::new(),
            next: String::new(),
            error: link
                .map(|l| format!("{l} is a link that leads out of the repo or to nothing"))
                .unwrap_or_default(),
        }
    });
    // Without `--init` the repo step is always `init --dry-run`.
    let look = dry || !init;
    if dry || !out.update {
        // A dry run asks this ktb's `init` what it would change. When a
        // newer ktb would be installed first, that one's `init` runs
        // instead and may change more; this ktb's `init` has nothing to
        // say about files a newer ktb than itself wrote.
        let theirs = |r: &RepoOut| {
            dry && out.update
                && matches!(
                    ktesio_hosts::stale(Path::new(&r.root)),
                    Some(ktesio_hosts::Stale::Newer(_))
                )
        };
        if let Some(r) = repo.as_mut().filter(|r| r.stale && !theirs(r)) {
            refresh(&exe, &out.latest, &yanked, r, look, init);
        }
        out.repo = repo;
        return Ok(out);
    }
    match m {
        _ if back && !m.goes_back() => {
            return Err(Error::env(format!(
                "ktb {VERSION} was withdrawn, and {}. To go back to ktb {}: {}. {}",
                match m {
                    Method::Brew => "Homebrew has no way back that ktb could run",
                    Method::Mise => "mise pins its version",
                    _ => "this one was built from source",
                },
                out.latest,
                out.command,
                out.note
            )));
        }
        Method::Brew | Method::Cargo => {
            let argv = argv(m, &out.latest);
            // Their progress goes to stderr, so stdout stays our JSON.
            let st = Command::new(&argv[0])
                .args(&argv[1..])
                .stdin(Stdio::null())
                .stdout(std::io::stderr())
                .status()
                .map_err(|e| Error::env(format!("{}: {e}", argv[0])))?;
            if !st.success() {
                return Err(Error::env(format!("`{}` failed", out.command)));
            }
            // brew upgrade succeeds with nothing to do when the tap hasn't
            // caught up with the release yet: check what is installed. The
            // `ktb` brew links is the one that runs, so it answers when it
            // is there; a keg that failed to link stays in the Cellar.
            let linked = Some(installed_exe(&exe, m)).filter(|p| p.is_file());
            let listed = m == Method::Brew && linked.is_none();
            let said = if listed {
                Command::new("brew")
                    .args(["list", "--versions", "ktb"])
                    .stdin(Stdio::null())
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_default()
            } else {
                ktesio_hosts::version(linked.as_deref().unwrap_or(&exe), PROBE).unwrap_or_default()
            };
            if !has_latest(&said, &out.latest, listed) {
                return Err(Error::env(format!(
                    "`{}` left {said:?}, not ktb {}; the {} package may lag the release by a few minutes, so try again later",
                    out.command,
                    out.latest,
                    if m == Method::Brew {
                        "Homebrew"
                    } else {
                        "crates.io"
                    }
                )));
            }
        }
        Method::Source => {
            return Err(Error::env(format!(
                "this ktb {}was built from source; update with `{}`",
                if withdrawn {
                    format!("({VERSION}) was withdrawn. It ")
                } else {
                    String::new()
                },
                out.command
            )));
        }
        // Replacing the file would leave mise's `<version>` folder holding
        // another version, and the repo's pin saying one thing while `ktb`
        // is another.
        Method::Mise => {
            return Err(Error::env(format!(
                "this ktb ({VERSION}) {}is installed by mise, which pins its version. If the pin has moved, run `mise install`. To move it to {}: {}",
                if withdrawn { "was withdrawn. It " } else { "" },
                out.latest,
                out.command
            )));
        }
        Method::Binary => replace(&exe, &out.latest)?,
    }
    out.updated = true;
    if let Some(r) = repo.as_mut().filter(|r| r.error.is_empty()) {
        // The new binary answers: its packaged files are the ones to match.
        let new = Some(installed_exe(&exe, m)).filter(|p| p.is_file());
        let new = new.as_deref().unwrap_or(&exe);
        refresh(new, &out.latest, &yanked, r, look, init);
    }
    out.repo = repo;
    Ok(out)
}

/// What the folder an update works in is called, before its pid.
const TMP: &str = ".ktb-update-";

/// Download the release archive for `v`, check it against SHA256SUMS, make
/// sure it runs, and move it over `exe` in one rename.
fn replace(exe: &Path, v: &str) -> Result<()> {
    let t = target().ok_or_else(|| {
        Error::env(format!(
            "no release binary for {}-{}; use `cargo install --locked ktesio-build`",
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
    })?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::env("ktb has no parent folder"))?;
    // Next to exe, so the final rename stays on one filesystem. A leftover
    // from a killed run with the same pid is ours to clear.
    let tmp = dir.join(format!("{TMP}{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir(&tmp).map_err(|e| {
        Error::env(format!(
            "can't write to {}: {e}. Run `ktb update` as a user who can, or install ktb in a folder you own",
            dir.display()
        ))
    })?;
    let res = fetch_and_swap(exe, v, t, &tmp);
    let _ = fs::remove_dir_all(&tmp);
    res
}

fn fetch_and_swap(exe: &Path, v: &str, target: &str, tmp: &Path) -> Result<()> {
    let name = format!("ktb-v{v}-{target}");
    let archive = format!("{name}.{}", if cfg!(windows) { "zip" } else { "tar.gz" });
    let base = format!("{}/v{v}", releases_url());
    let a = tmp.join(&archive);
    curl(&format!("{base}/{archive}"), Some(&a), 600)?;
    let sums = curl(&format!("{base}/SHA256SUMS"), None, 60)?;
    let want = crate::provenance::parse_sums_entry(&sums, &archive)?;
    let got = hex(&sha256(&fs::read(&a)?));
    if got != want {
        return Err(Error::env(format!(
            "checksum mismatch for {archive}: SHA256SUMS says {want}, download is {got}"
        )));
    }
    let bundle = fetch_provenance(&base, &archive, &got)?;
    let policy = crate::provenance::Policy::for_release(v);
    let _proof = verify_with_auto_refresh(
        &bundle,
        &policy,
        &archive,
        &got,
        &sums,
        !has_explicit_provenance_root(),
        crate::tuf::now_unix(),
        load_trusted_roots,
        || crate::tuf::refresh().map(|_| ()),
    )?;
    // Windows 10+ ships bsdtar, which reads zip; name it, since Git's GNU tar
    // may come first on PATH. Relative names keep `C:` out of tar's args.
    let tar = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(root).join("System32").join("tar.exe")
    } else {
        PathBuf::from("tar")
    };
    let st = Command::new(tar)
        .arg(if cfg!(windows) { "-xf" } else { "-xzf" })
        .arg(&archive)
        .current_dir(tmp)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| Error::env(format!("tar: {e}")))?;
    if !st.success() {
        return Err(Error::env(format!("could not unpack {archive}")));
    }
    let new = tmp
        .join(&name)
        .join(if cfg!(windows) { "ktb.exe" } else { "ktb" });
    if !fs::symlink_metadata(&new).is_ok_and(|m| m.is_file()) {
        return Err(Error::env(format!("{archive} has no ktb file")));
    }
    let (st, said) = ktesio_hosts::ask_version(&new, PROBE, &[]).map_err(|e| {
        Error::env(match e {
            NoAnswer::Start(e) => format!("the new ktb doesn't run: {e}"),
            NoAnswer::Slow => format!(
                "the new ktb did not say its version in {} s",
                PROBE.as_secs()
            ),
        })
    })?;
    if !st.success() || said != format!("ktb {v}") {
        return Err(Error::env(format!(
            "the new ktb reports {said:?}, expected \"ktb {v}\""
        )));
    }
    swap(&new, exe)
}

/// Verify release provenance, automatically refreshing TUF trusted roots once
/// when cached/embedded roots are expired or verification fails with a root-trust error.
#[allow(clippy::too_many_arguments)]
fn verify_with_auto_refresh<L, R>(
    bundle: &[u8],
    policy: &crate::provenance::Policy,
    archive: &str,
    got: &str,
    sums: &[u8],
    auto_tuf: bool,
    now_unix: i64,
    mut load_roots: L,
    mut refresh: R,
) -> Result<crate::provenance::VerifiedProof>
where
    L: FnMut() -> Result<crate::provenance::TrustedRoots>,
    R: FnMut() -> Result<()>,
{
    let mut roots = load_roots()?;
    let mut refreshed = false;
    if auto_tuf && roots.needs_refresh_at(now_unix) {
        refresh().map_err(|e| {
            Error::env(format!(
                "embedded/cached Sigstore trusted roots expired and TUF refresh failed: {e}; installed nothing. \
                 The installed ktb and repository were left unchanged"
            ))
        })?;
        roots = load_roots()?;
        refreshed = true;
    }
    match crate::provenance::verify_release(bundle, &roots, policy, archive, got, sums) {
        Ok(proof) => Ok(proof),
        Err(e) if auto_tuf && !refreshed && crate::provenance::is_root_trust_error(&e) => {
            match refresh().and_then(|()| load_roots()) {
                Ok(fresh) => crate::provenance::verify_release(
                    bundle, &fresh, policy, archive, got, sums,
                )
                .map_err(|e2| {
                    Error::env(format!(
                        "release provenance check failed for {archive} even after TUF root refresh: {e2}; installed nothing. \
                         The installed ktb and repository were left unchanged. \
                         Retry later, verify manually with `gh attestation verify`, or update through Homebrew, Cargo or mise"
                    ))
                }),
                Err(tuf_err) => Err(Error::env(format!(
                    "release provenance check failed for {archive}: {e} (automatic TUF root refresh also failed: {tuf_err}); installed nothing. \
                     The installed ktb and repository were left unchanged. \
                     Retry later, verify manually with `gh attestation verify`, or update through Homebrew, Cargo or mise"
                ))),
            }
        }
        Err(e) => Err(Error::env(format!(
            "release provenance check failed for {archive}: {e}; installed nothing. \
             The installed ktb and repository were left unchanged. \
             Retry later, verify manually with `gh attestation verify`, or update through Homebrew, Cargo or mise"
        ))),
    }
}

#[cfg(not(windows))]
fn swap(new: &Path, exe: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(exe).map_or(0o755, |m| m.permissions().mode());
    fs::set_permissions(new, fs::Permissions::from_mode(mode | 0o111))?;
    // A running binary can be replaced on Unix: it keeps the old inode.
    fs::rename(new, exe)?;
    Ok(())
}

/// Whether `name` is one [`old_exe`] gives, or `.ktb-old.exe`, which every
/// replaced binary was called before.
fn is_old_exe(name: &str) -> bool {
    name.strip_prefix(".ktb-old")
        .and_then(|n| n.strip_suffix(".exe"))
        .is_some_and(|n| n.is_empty() || n.starts_with('-'))
}

/// Where Windows moves the binary that update `pid` replaces at `secs`. The
/// name is its own: a session that still runs an older one locks that file.
#[cfg(any(windows, test))]
fn old_exe(exe: &Path, pid: u32, secs: u64) -> PathBuf {
    exe.with_file_name(format!(".ktb-old-{pid}-{secs}.exe"))
}

#[cfg(windows)]
fn swap(new: &Path, exe: &Path) -> Result<()> {
    // Windows can't overwrite a running exe, but it can rename it.
    let old = old_exe(exe, std::process::id(), now());
    fs::rename(exe, &old)?;
    if let Err(e) = fs::rename(new, exe) {
        let _ = fs::rename(&old, exe);
        return Err(e.into());
    }
    Ok(())
}

pub fn human(o: &UpdateOut, dry: bool, init: bool) -> String {
    let back = o.withdrawn && newer(o.current, &o.latest);
    let mut s = if o.updated {
        format!(
            "{}ktb {} -> {} ({})\n",
            if o.withdrawn {
                format!("ktb {} was withdrawn\n", o.current)
            } else {
                String::new()
            },
            o.current,
            o.latest,
            o.method_name()
        )
    } else if !o.update {
        format!("ktb {} is the latest\n", o.current)
    } else if dry && back && !o.method.goes_back() {
        format!(
            "ktb {} was withdrawn. To go back to ktb {}: {}\n",
            o.current, o.latest, o.command
        )
    } else if dry && back {
        format!(
            "ktb {} was withdrawn. `ktb update` would go back to ktb {}: {}\n",
            o.current, o.latest, o.command
        )
    } else if dry {
        let gone = if o.withdrawn {
            ", which was withdrawn"
        } else {
            ""
        };
        if o.method == Method::Mise {
            format!(
                "ktb {} is out (you have {}{gone}, pinned by mise). To move the pin: {}\n",
                o.latest, o.current, o.command
            )
        } else {
            format!(
                "ktb {} is out (you have {}{gone}). `ktb update` would run: {}\n",
                o.latest, o.current, o.command
            )
        }
    } else {
        String::new()
    };
    if !o.note.is_empty() {
        s.push_str(&format!("{}\n", o.note));
    }
    if let Some(r) = &o.repo {
        if dry && (r.stale || (init && o.update)) {
            s.push_str(&if init {
                format!(
                    "`ktb update --init` would also refresh the skills and agents in {}\n",
                    r.root
                )
            } else {
                format!(
                    "`ktb update` would leave the skills and agents in {} as they are; `ktb init` refreshes them\n",
                    r.root
                )
            });
        }
        if !r.error.is_empty() {
            s.push_str(&format!(
                "skills and agents in {} {} {}: {}\n",
                r.root,
                if dry { "would not be" } else { "were not" },
                if init { "refreshed" } else { "checked" },
                r.error
            ));
        } else if !dry && !r.next.is_empty() {
            s.push_str(&format!(
                "the skills and agents in {} are behind this ktb; `ktb init` would change {} file(s):\n",
                r.root, r.changed
            ));
            for f in &r.files {
                s.push_str(&format!("  {f}\n"));
            }
            s.push_str(
                "`ktb update` left them as they are: run `ktb init` on the branch that should carry them, or `ktb update --init` to write them here\n",
            );
        } else if dry {
            if r.changed > 0 {
                s.push_str(&format!(
                    "this ktb would change {} installed file(s):\n",
                    r.changed
                ));
                for f in &r.files {
                    s.push_str(&format!("  {f}\n"));
                }
            }
            if o.update {
                s.push_str(&if init {
                    format!(
                        "ktb {}'s `init` does the refresh and may change more\n",
                        o.latest
                    )
                } else {
                    format!(
                        "`ktb update` then lists what ktb {}'s `init` would change\n",
                        o.latest
                    )
                });
            }
        } else if r.changed > 0 {
            s.push_str(&format!(
                "refreshed {} installed file(s) in {}\n",
                r.changed, r.root
            ));
        } else {
            s.push_str(&format!("skills and agents in {} are current\n", r.root));
        }
        let mut user = 0;
        for skip in &r.skips {
            let path = one_line(&skip.path);
            // Only init's user-level gate warrants suggesting --yes.
            // An older init may give no reason at all.
            if skip.note == "user-level; rerun with --yes" {
                user += 1;
                s.push_str(&format!("  skipped {path} (user-level)\n"));
            } else {
                let note = one_line(&skip.note);
                let why = if note.is_empty() {
                    "check `ktb doctor`"
                } else {
                    &note
                };
                s.push_str(&format!("  skipped {path}: {why}\n"));
            }
        }
        if user > 0 {
            s.push_str(&format!(
                "{user} user-level file(s) skipped; run `ktb init --yes` only with approval\n"
            ));
        }
    }
    s
}

impl UpdateOut {
    fn method_name(&self) -> &'static str {
        match self.method {
            Method::Brew => "brew",
            Method::Cargo => "cargo",
            Method::Mise => "mise",
            Method::Source => "source",
            Method::Binary => "binary",
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 (FIPS 180-4), to check release archives without a dependency.
pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let full = data.len() / 64 * 64;
    let mut tail = data[full..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in data[..full].chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for (k, wi) in K.iter().zip(w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(*k)
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (o, x) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&x.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// int-c0kkth#ac4: brew may list older versions, in any order, and a
    /// formula revision; the latest must be one of them, as a whole word.
    #[test]
    fn brew_list_with_old_versions_holds_the_latest() {
        let brew = |said| has_latest(said, "0.0.34", true);
        assert!(brew("ktb 0.0.34"));
        assert!(brew("ktb 0.0.33 0.0.34"));
        assert!(brew("ktb 0.0.34 0.0.33"));
        assert!(brew("ktb 0.0.33 0.0.34_1"));
        assert!(!brew("ktb 0.0.33"));
        assert!(!brew("ktb 0.0.340"));
        assert!(!brew("ktb 0.0.34_"));
        assert!(!brew("ktb 0.0.34-rc1"));
        assert!(!brew("ktbx 0.0.34"));
        assert!(!brew("0.0.34"));
        assert!(!brew(""));
        // `ktb --version` prints exactly one version.
        assert!(has_latest("ktb 0.0.34", "0.0.34", false));
        assert!(!has_latest("ktb 0.0.33 0.0.34", "0.0.34", false));
    }

    /// int-e7wcqn#ac1, int-e7wcqn#ac3: a dry run's text lists the files, and says when a newer
    /// ktb's init would do the refresh instead. int-vg9cj4#ac2, int-vg9cj4#ac3: only `--init`
    /// writes them; without it the text names `ktb init`.
    #[test]
    fn dry_run_text_lists_the_files() {
        let mut o = UpdateOut {
            current: VERSION,
            latest: "9.9.9".into(),
            update: false,
            method: Method::Binary,
            exe: "/x/ktb".into(),
            command: String::new(),
            withdrawn: false,
            note: String::new(),
            updated: false,
            repo: Some(RepoOut {
                root: "/r".into(),
                stale: true,
                changed: 2,
                files: vec!["a/SKILL.md".into(), ".ktesio/installed".into()],
                skipped: 0,
                skips: Vec::new(),
                next: "ktb init".into(),
                error: String::new(),
            }),
        };
        let text = human(&o, true, true);
        assert!(
            text.ends_with(
                "`ktb update --init` would also refresh the skills and agents in /r\nthis ktb would change 2 installed file(s):\n  a/SKILL.md\n  .ktesio/installed\n"
            ),
            "{text}"
        );
        // A newer ktb would be installed first: said with files and without.
        o.update = true;
        let more = "ktb 9.9.9's `init` does the refresh and may change more\n";
        let text = human(&o, true, true);
        assert!(
            text.ends_with(&format!("  .ktesio/installed\n{more}")),
            "{text}"
        );
        let r = o.repo.as_mut().unwrap();
        (r.stale, r.changed) = (false, 0);
        r.files.clear();
        r.next.clear();
        let text = human(&o, true, true);
        assert!(
            text.ends_with(&format!("skills and agents in /r\n{more}")),
            "{text}"
        );
        assert!(!human(&o, false, true).contains("would change"));
        // Without `--init`: a current repo gets no `ktb init` line, only
        // what the update will report.
        let then = "`ktb update` then lists what ktb 9.9.9's `init` would change\n";
        let text = human(&o, true, false);
        assert!(text.ends_with(then), "{text}");
        assert!(!text.contains("ktb init"), "{text}");
        // A stale one does.
        o.repo.as_mut().unwrap().stale = true;
        let text = human(&o, true, false);
        assert!(
            text.ends_with(&format!(
                "`ktb update` would leave the skills and agents in /r as they are; `ktb init` refreshes them\n{then}"
            )),
            "{text}"
        );
    }
    /// int-vg9cj4#ac2: a real run that left the repo names the files and `ktb init`.
    #[test]
    fn update_text_names_init_for_files_it_left() {
        let o = UpdateOut {
            current: VERSION,
            latest: "9.9.9".into(),
            update: true,
            method: Method::Binary,
            exe: "/x/ktb".into(),
            command: String::new(),
            withdrawn: false,
            note: String::new(),
            updated: true,
            repo: Some(RepoOut {
                root: "/r".into(),
                stale: true,
                changed: 1,
                files: vec![".ktesio/installed".into()],
                skipped: 0,
                skips: Vec::new(),
                next: "ktb init".into(),
                error: String::new(),
            }),
        };
        let text = human(&o, false, false);
        assert!(
            text.ends_with(
                "the skills and agents in /r are behind this ktb; `ktb init` would change 1 file(s):\n  .ktesio/installed\n`ktb update` left them as they are: run `ktb init` on the branch that should carry them, or `ktb update --init` to write them here\n"
            ),
            "{text}"
        );
        assert!(!text.contains("refreshed"), "{text}");
    }

    /// int-6215cs#ac8: two updates on Windows never move the old binary to
    /// the same name, and the sweep knows every name one was given.
    #[test]
    fn replaced_windows_binaries_get_their_own_name() {
        let exe = Path::new("/x/ktb.exe");
        let (a, b, c) = (old_exe(exe, 7, 1), old_exe(exe, 7, 2), old_exe(exe, 8, 1));
        assert!(a != b && a != c && b != c);
        assert_eq!(a.parent(), exe.parent());
        for p in [&a, &b, &c] {
            assert!(is_old_exe(file_name(Some(p)).unwrap()), "{p:?}");
        }
        assert!(is_old_exe(".ktb-old.exe"));
        for other in ["ktb.exe", ".ktb-older.exe", ".ktb-old-1", "x.ktb-old.exe"] {
            assert!(!is_old_exe(other), "{other}");
        }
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
            yanked: "0.1.0".into(),
        };
        let s = format!(
            "checked {}\nlatest {}\nnoted {}\nyanked {}\n",
            c.checked, c.latest, c.noted, c.yanked
        );
        assert_eq!(Cache::parse(&s), c);
        assert_eq!(Cache::parse("garbage"), Cache::default());
    }

    #[test]
    fn sha256_matches_known_vectors() {
        let v = |s: &[u8]| hex(&sha256(s));
        assert_eq!(
            v(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            v(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            v(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            v(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn brew_refreshes_with_the_prefix_binary() {
        let p = |s: &str, m| installed_exe(Path::new(s), m);
        assert_eq!(
            p("/opt/homebrew/Cellar/ktb/0.1.0/bin/ktb", Method::Brew),
            Path::new("/opt/homebrew/bin/ktb")
        );
        assert_eq!(
            p("/usr/local/Cellar/ktb/0.1.0/bin/ktb", Method::Brew),
            Path::new("/usr/local/bin/ktb")
        );
        assert_eq!(p("/x/ktb", Method::Brew), Path::new("/x/ktb"));
        assert_eq!(
            p("/home/u/.cargo/bin/ktb", Method::Cargo),
            Path::new("/home/u/.cargo/bin/ktb")
        );
    }

    #[test]
    fn method_comes_from_the_binary_path() {
        let cargo = Path::new("/home/u/.cargo/bin");
        let m = |p: &str| method(Path::new(p), Some(cargo), None);
        assert_eq!(m("/opt/homebrew/Cellar/ktb/0.1.0/bin/ktb"), Method::Brew);
        assert_eq!(m("/usr/local/Cellar/ktb/0.1.0/bin/ktb"), Method::Brew);
        assert_eq!(m("/home/u/.cargo/bin/ktb"), Method::Cargo);
        assert_eq!(m("/src/build/target/release/ktb"), Method::Source);
        assert_eq!(
            m("/src/build/target/x86_64-unknown-linux-gnu/release/ktb"),
            Method::Source
        );
        assert_eq!(m("/home/u/.local/bin/ktb"), Method::Binary);
        assert_eq!(m("/usr/local/bin/ktb"), Method::Binary);
        assert_eq!(m("/home/u/release/ktb"), Method::Binary);
        // int-4ekwpx#ac1: mise's folders, by name or by $MISE_DATA_DIR.
        for p in [
            "/home/u/.local/share/mise/installs/github-ktesio-build/0.0.5/ktb",
            "/Users/u/.local/share/mise/installs/cargo-ktesio-build/0.0.5/bin/ktb",
            "/home/u/.local/share/mise/installs/ubi-ktesio-build/latest/ktb",
        ] {
            assert_eq!(m(p), Method::Mise, "{p}");
        }
        assert_eq!(m("/home/u/mise/ktb"), Method::Binary);
        assert_eq!(m("/home/u/installs/mise/ktb"), Method::Binary);
        // The daily line stays quiet for a pin.
        assert_eq!(out_line("9.9.9", Some(Method::Mise)), None);
        assert!(
            out_line("9.9.9", Some(Method::Binary))
                .unwrap()
                .ends_with("Run `ktb update`.")
        );
        let moved = Path::new("/data/tools/installs");
        assert_eq!(
            method(
                Path::new("/data/tools/installs/github-ktesio-build/0.0.5/ktb"),
                Some(cargo),
                Some(moved)
            ),
            Method::Mise
        );
    }

    /// int-tgaz61#ac1: expired roots or root-trust errors trigger one automatic
    /// TUF refresh and retry; non-root errors or failed refreshes fail closed.
    #[test]
    fn verify_with_auto_refresh_handles_expiry_rotation_and_fail_closed() {
        let fix = |name: &str| {
            let p = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../scripts/fixtures/provenance")
                .join(name);
            String::from_utf8(fs::read(p).unwrap())
                .unwrap()
                .replace("\r\n", "\n")
                .into_bytes()
        };
        let sums = fix("SHA256SUMS");
        let bundle = fix("bundle.jsonl");
        let archive = "ktb-v0.0.36-aarch64-apple-darwin.tar.gz";
        let digest = "6a8878f00be35dfaf8268ceb28be17c385430ef88155cce2b58c61fb20ddf016";
        let policy = crate::provenance::Policy::for_release("0.0.36");
        let good = crate::provenance::embedded_roots().unwrap();

        let mut stale_json: serde_json::Value =
            serde_json::from_str(crate::provenance::EMBEDDED_TRUSTED_ROOT).unwrap();
        for tl in stale_json["tlogs"].as_array_mut().unwrap() {
            tl["logId"]["keyId"] =
                serde_json::Value::String("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into());
        }
        let stale = crate::provenance::parse_trusted_roots(&stale_json.to_string()).unwrap();

        // 1. Root-trust failure triggers refresh once and succeeds with fresh roots.
        let refreshed = std::cell::Cell::new(false);
        let proof = verify_with_auto_refresh(
            &bundle,
            &policy,
            archive,
            digest,
            &sums,
            true,
            1_798_000_000,
            || {
                Ok(if refreshed.get() {
                    good.clone()
                } else {
                    stale.clone()
                })
            },
            || {
                refreshed.set(true);
                Ok(())
            },
        )
        .unwrap();
        assert!(refreshed.get());
        assert_eq!(proof.source_ref, "refs/heads/main");

        // 2. Expired roots (year 2033) proactively refresh before verification.
        let mut proactive = false;
        let proof2 = verify_with_auto_refresh(
            &bundle,
            &policy,
            archive,
            digest,
            &sums,
            true,
            2_000_000_000,
            || Ok(good.clone()),
            || {
                proactive = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(proactive);
        assert_eq!(proof2, proof);

        // 3. Proactive refresh failure fails closed.
        let err = verify_with_auto_refresh(
            &bundle,
            &policy,
            archive,
            digest,
            &sums,
            true,
            2_000_000_000,
            || Ok(good.clone()),
            || Err(Error::env("tuf offline")),
        )
        .unwrap_err();
        assert!(err.to_string().contains("TUF refresh failed"), "{err}");

        // 4. Reactive refresh failure fails closed.
        let err = verify_with_auto_refresh(
            &bundle,
            &policy,
            archive,
            digest,
            &sums,
            true,
            1_798_000_000,
            || Ok(stale.clone()),
            || Err(Error::env("tuf rollback")),
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("automatic TUF root refresh also failed"),
            "{err}"
        );

        // 5. Non-root failure (wrong archive digest) fails closed without refreshing.
        let mut called = false;
        let err = verify_with_auto_refresh(
            &bundle,
            &policy,
            archive,
            &"0".repeat(64),
            &sums,
            true,
            1_798_000_000,
            || Ok(good.clone()),
            || {
                called = true;
                Ok(())
            },
        )
        .unwrap_err();
        assert!(!called);
        assert!(err.to_string().contains("checksum mismatch"), "{err}");
    }
}
