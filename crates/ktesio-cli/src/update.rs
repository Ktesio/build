//! Self-update. `ktb update --dry-run` says what is newer and how it would
//! install; `ktb update` installs it the way `ktb` was installed: brew,
//! cargo, or by replacing a release binary in place.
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
    fn save(&self, p: &Path) -> bool {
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
        ok
    }
}

/// A version as `major.minor.patch[-pre]`, ordered by semver precedence.
#[derive(Debug, PartialEq, Eq)]
struct Ver<'a> {
    num: [u64; 3],
    pre: Option<&'a str>,
}

fn ver(s: &str) -> Option<Ver<'_>> {
    // Strict: the version reaches URLs, paths, a cargo argument and the
    // terminal, so only `X.Y.Z` or `X.Y.Z-pre` with [0-9A-Za-z.-] passes.
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    if pre.is_some_and(|p| {
        p.is_empty()
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    }) {
        return None;
    }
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
    // Not waited on: the child outlives this process and writes the cache.
    let _ = c.spawn();
}

/// How this `ktb` was installed, from where the running binary lives.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Brew,
    Cargo,
    Source,
    Binary,
}

fn file_name(p: Option<&Path>) -> Option<&str> {
    p?.file_name()?.to_str()
}

fn method(exe: &Path, cargo_bin: Option<&Path>) -> Method {
    let name = file_name;
    let parent = exe.parent();
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        Method::Brew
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

#[derive(Serialize)]
pub struct UpdateOut {
    pub current: &'static str,
    pub latest: String,
    /// A newer version exists.
    pub update: bool,
    pub method: Method,
    pub exe: String,
    /// What `ktb update` runs, or did.
    pub command: String,
    /// This run installed it.
    pub updated: bool,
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

fn command_for(m: Method, latest: &str, exe: &Path) -> String {
    match m {
        Method::Brew | Method::Cargo => argv(m, latest).join(" "),
        Method::Source => "git pull && cargo install --path crates/ktesio-cli".into(),
        Method::Binary => format!(
            "replace {} with the v{latest} release binary",
            exe.display()
        ),
    }
}

/// `ktb update [--dry-run]`. Never prompts: typing it is the consent.
pub fn run(dry: bool) -> Result<UpdateOut> {
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let m = method(&exe, cargo_bin().as_deref());
    #[cfg(windows)]
    if !dry && m == Method::Binary {
        // Left behind by the last update, which can't delete a running exe.
        let _ = fs::remove_file(old_exe(&exe));
    }
    let latest = fetch_latest()?;
    let mut out = UpdateOut {
        current: VERSION,
        update: newer(&latest, VERSION),
        method: m,
        exe: exe.display().to_string(),
        command: command_for(m, &latest, &exe),
        latest,
        updated: false,
    };
    if dry || !out.update {
        return Ok(out);
    }
    match m {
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
            // caught up with the release yet: check what is installed.
            let (cmd, args): (&Path, &[&str]) = match m {
                Method::Brew => (Path::new("brew"), &["list", "--versions", "ktb"]),
                _ => (&exe, &["--version"]),
            };
            let said = Command::new(cmd)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            if said != format!("ktb {}", out.latest) {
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
                "this ktb was built from source; update with `{}`",
                out.command
            )));
        }
        Method::Binary => replace(&exe, &out.latest)?,
    }
    out.updated = true;
    Ok(out)
}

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
    let tmp = dir.join(format!(".ktb-update-{}", std::process::id()));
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
    let want = String::from_utf8_lossy(&sums)
        .lines()
        .find_map(|l| {
            let (h, f) = l.split_once(char::is_whitespace)?;
            (f.trim().trim_start_matches('*') == archive).then(|| h.to_ascii_lowercase())
        })
        .ok_or_else(|| Error::env(format!("SHA256SUMS has no line for {archive}")))?;
    let got = hex(&sha256(&fs::read(&a)?));
    if got != want {
        return Err(Error::env(format!(
            "checksum mismatch for {archive}: SHA256SUMS says {want}, download is {got}"
        )));
    }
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
    let o = Command::new(&new)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::env(format!("the new ktb doesn't run: {e}")))?;
    let said = String::from_utf8_lossy(&o.stdout);
    if !o.status.success() || said.trim() != format!("ktb {v}") {
        return Err(Error::env(format!(
            "the new ktb reports {:?}, expected \"ktb {v}\"",
            said.trim()
        )));
    }
    swap(&new, exe)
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

#[cfg(windows)]
fn old_exe(exe: &Path) -> PathBuf {
    exe.with_file_name(".ktb-old.exe")
}

#[cfg(windows)]
fn swap(new: &Path, exe: &Path) -> Result<()> {
    // Windows can't overwrite a running exe, but it can rename it.
    let old = old_exe(exe);
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old)?;
    if let Err(e) = fs::rename(new, exe) {
        let _ = fs::rename(&old, exe);
        return Err(e.into());
    }
    Ok(())
}

pub fn human(o: &UpdateOut, dry: bool) -> String {
    if o.updated {
        format!("ktb {} -> {} ({})\n", o.current, o.latest, o.method_name())
    } else if !o.update {
        format!("ktb {} is the latest\n", o.current)
    } else if dry {
        format!(
            "ktb {} is out (you have {}). `ktb update` would run: {}\n",
            o.latest, o.current, o.command
        )
    } else {
        String::new()
    }
}

impl UpdateOut {
    fn method_name(&self) -> &'static str {
        match self.method {
            Method::Brew => "brew",
            Method::Cargo => "cargo",
            Method::Source => "source",
            Method::Binary => "binary",
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 (FIPS 180-4), to check release archives without a dependency.
fn sha256(data: &[u8]) -> [u8; 32] {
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
        assert_eq!(ver("1.2.3-rc.1").unwrap().num, [1, 2, 3]);
        for bad in [
            "1.2.3+b",
            "1.2.3+ --git x",
            "1.2.3-",
            "1.2.3-a/b",
            "1.2.3-\x1b[31m",
            " 1.2.3",
            "v1.2.3",
        ] {
            assert_eq!(ver(bad), None, "{bad}");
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
        };
        let s = format!(
            "checked {}\nlatest {}\nnoted {}\n",
            c.checked, c.latest, c.noted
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
    fn method_comes_from_the_binary_path() {
        let cargo = Path::new("/home/u/.cargo/bin");
        let m = |p: &str| method(Path::new(p), Some(cargo));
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
    }
}
