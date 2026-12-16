//! Whether this server has been outlived: a host keeps the `ktb mcp` it
//! started for the whole session, so `ktb` may be updated under it. Asked
//! on every tool call, so it costs a few stats: what the files say is
//! read again only when a stat changed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ktesio_hosts as hosts;
use ktesio_model::{self as model, VERSION, newer};
use ktesio_store::{self as store, Store};
use serde_json::Value;

/// How long a `ktb` may take to say its version, as doctor waits: the first
/// run of a new file may be scanned first.
const ASK: Duration = Duration::from_secs(5);
/// How often one that says nothing is asked, a call apart: it may have been
/// slow once, and a broken one must not hold up every call.
const TRIES: u8 = 3;

/// A newer `ktb` than this one, and what showed it.
#[derive(Debug, PartialEq)]
pub(crate) enum Outlived {
    /// A restart starts it.
    Binary(Newer),
    /// It wrote this repo's index.
    Index(String),
    /// It set this repo up, maybe on another machine: the stamp is
    /// committed. Nothing here says a restart would start it.
    Stamp(String),
}

/// The newer `ktb` a restart starts.
#[derive(Debug, PartialEq)]
pub(crate) struct Newer {
    version: String,
    at: PathBuf,
    /// This server's own binary.
    own: PathBuf,
    /// Only the index it wrote counts against this server: a full sync by
    /// this version takes that back.
    index_only: bool,
}

impl Outlived {
    fn what(&self) -> String {
        let ours = format!("this session's ktesio server is ktb {VERSION}");
        match self {
            Outlived::Binary(n) => format!(
                "ktb {} is installed now ({}); {ours}. Restart the session.",
                n.version,
                n.at.display()
            ),
            Outlived::Index(v) => format!(
                "ktb {v} wrote this repo's index; {ours}. If `ktb --version` is older than {v}, run `ktb update`. Then restart the session."
            ),
            Outlived::Stamp(v) => format!(
                "ktb {v} last set this repo up; {ours}. Run `ktb update` (or move the mise pin), then restart the session."
            ),
        }
    }

    /// The note every tool reply carries.
    pub(crate) fn note(&self) -> String {
        let mut s = self.what();
        if !matches!(self, Outlived::Stamp(_)) {
            s.push_str(
                " Until then record, plan, verify, sync and digest (without peek) are refused.",
            );
        }
        s
    }

    /// The error for a call that would write, `None` when it may run.
    /// A stamp alone blocks nothing: it is committed, so a restart may
    /// bring back this same version (dec-k2q99f).
    pub(crate) fn refuse(&self, tool: &str, args: &Value) -> Option<String> {
        let else_do = match self {
            Outlived::Stamp(_) => return None,
            _ if !writes(tool, args) => return None,
            Outlived::Binary(n) => {
                let own = n.own.display();
                let back = if n.index_only {
                    format!(
                        " It wrote this repo's index too: to stay on ktb {VERSION}, run `{own} sync --full` in a shell instead."
                    )
                } else {
                    String::new()
                };
                format!(
                    "To go on before that, run `ktb {tool} --json` in a shell. If a restarted session says this again, its host starts {own}: update or remove that one.{back}"
                )
            }
            Outlived::Index(_) => {
                format!("To stay on ktb {VERSION}, run its `ktb sync --full` in a shell instead.")
            }
        };
        Some(format!(
            "{tool} refused, nothing was written: {} {else_do}",
            self.what()
        ))
    }
}

/// Whether the call writes records, run state, the index or a commit. A
/// digest moves the mark the next one starts from, unless it peeks.
fn writes(tool: &str, args: &Value) -> bool {
    match tool {
        "record" | "plan" | "verify" | "sync" => true,
        "digest" => args["peek"] != true || !args["accept"].is_null() || !args["reject"].is_null(),
        _ => false,
    }
}

/// What tells one file from its replacement, links followed.
#[derive(Clone, Debug, PartialEq)]
struct Sig(u64, Option<SystemTime>, (u64, u64));

fn sig(p: &Path) -> Option<Sig> {
    let m = std::fs::metadata(p).ok()?;
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    };
    #[cfg(not(unix))]
    let id = (0, 0);
    Some(Sig(m.len(), m.modified().ok(), id))
}

/// Files and what they were when looked at.
type Look = Vec<(PathBuf, Option<Sig>)>;

fn look(files: impl IntoIterator<Item = PathBuf>) -> Look {
    files
        .into_iter()
        .map(|p| {
            let s = sig(&p);
            (p, s)
        })
        .collect()
}

/// A version read from files, kept while they stay the same.
#[derive(Default)]
struct Kept {
    from: Look,
    version: Option<String>,
}

impl Kept {
    fn get<const N: usize>(
        &mut self,
        files: [PathBuf; N],
        read: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        let now = look(files);
        if now != self.from {
            (self.from, self.version) = (now, read());
        }
        self.version.clone()
    }
}

/// What a binary said when asked its version.
struct Asked {
    at: PathBuf,
    sig: Sig,
    /// The version the repo named then: a mise shim answers anew after an
    /// update, and its file stays the same.
    says: Option<String>,
    /// Its first line; `None` while it said nothing.
    line: Option<String>,
    tries: u8,
}

impl Asked {
    /// Its version, when newer than this server's.
    fn newer(&self) -> Option<String> {
        let v = self.line.as_ref()?.strip_prefix("ktb ")?.trim();
        newer(v, VERSION).then(|| v.to_string())
    }
}

/// What the server remembers between calls. The default one knows no
/// binaries, so it only reads the repo's own stamps.
#[derive(Default)]
pub(crate) struct Watch {
    env: hosts::Env,
    /// This server's binary as it was when the server started.
    own: Option<(PathBuf, Option<Sig>)>,
    /// The shim this server came from, if one did.
    shim: Option<PathBuf>,
    /// The `ktb` a host starts, as it was when the server started.
    first: Option<(PathBuf, Option<Sig>)>,
    asked: Vec<Asked>,
    stamp: Kept,
    index: Kept,
}

impl Watch {
    /// For a server that starts now.
    pub(crate) fn start() -> Watch {
        let own = std::env::current_exe().ok();
        let env = hosts::Env {
            path: std::env::var_os("PATH"),
            ..hosts::Env::default()
        };
        let shim = own
            .as_ref()
            .and_then(|own| env.each(hosts::MCP_CMD).find(|p| shim_of(p, own)));
        let seen = |p: PathBuf| {
            let s = sig(&p);
            (p, s)
        };
        let mut w = Watch {
            env,
            own: own.map(seen),
            shim,
            ..Watch::default()
        };
        w.first = w.restarts().map(seen);
        w
    }

    /// The `ktb` a host starts: the first on PATH. A mise shim puts the
    /// install it runs (and other tools' folders) before itself, so for a
    /// server that came from one it is the shim, which follows the pin.
    fn restarts(&self) -> Option<PathBuf> {
        self.shim
            .clone()
            .or_else(|| self.env.each(hosts::MCP_CMD).next())
    }

    /// The newer `ktb` that outlived this one, if any, by what is now true
    /// of `root`, its cache and the binaries.
    pub(crate) fn check(&mut self, root: &Path, open: Option<&Store>) -> Option<Outlived> {
        let stamp = self
            .stamp
            .get([root.join(model::STAMP_FILE)], || model::stamp_newer(root));
        let index = match open {
            Some(s) => store::written_by(&s.conn),
            None => {
                let db = root.join(".ktesio/cache").join(store::DB_FILE);
                // A commit to the cache shows in its log before the file.
                let wal = db.with_extension("db-wal");
                self.index.get([db, wal], || {
                    store::written_by(&store::open_read_only(root)?.ok()?)
                })
            }
        }
        .filter(|v| newer(v, VERSION));
        self.binary(index.as_ref(), stamp.as_ref())
            .map(Outlived::Binary)
            .or(index.map(Outlived::Index))
            .or(stamp.map(Outlived::Stamp))
    }

    /// The newer `ktb` a restart would start: this server's own file, or
    /// the one a host finds, when it changed since the server started. One
    /// that did not change was there when the host started this server
    /// instead, so a restart does the same again; but a shim stays as it is
    /// when an update or a moved pin has it run another version, so it is
    /// asked when the repo names a newer `ktb`, and counts while it does.
    /// One later on PATH is not started: it counts for nothing.
    fn binary(&mut self, index: Option<&String>, stamp: Option<&String>) -> Option<Newer> {
        let (own, was) = self.own.clone()?;
        let now = sig(&own);
        let says = index.or(stamp);
        let mut look = Vec::new();
        if let Some(s) = now.clone().filter(|s| Some(s) != was.as_ref()) {
            look.push((own.clone(), s, true));
        }
        if let Some(p) = self.restarts()
            && let Some(s) = sig(&p).filter(|s| Some(s) != was.as_ref() && Some(s) != now.as_ref())
        {
            let changed = !matches!(&self.first, Some((f, Some(was))) if *f == p && *was == s);
            look.push((p, s, changed));
        }
        look.into_iter().find_map(|(at, sig, changed)| {
            if !changed && (says.is_none() || self.shim.as_ref() != Some(&at)) {
                return None;
            }
            Some(Newer {
                version: self.ask(&at, sig, says)?,
                own: own.clone(),
                at,
                index_only: !changed && index.is_some() && stamp.is_none(),
            })
        })
    }

    /// The version of the `ktb` at `at`, when newer. It is run once for
    /// each change of its file and each version the repo names, or up to
    /// [`TRIES`] times while it says nothing.
    fn ask(&mut self, at: &Path, sig: Sig, says: Option<&String>) -> Option<String> {
        let mut tries = 0;
        if let Some(a) = self.asked.iter().find(|a| a.at == at && a.sig == sig) {
            if a.newer().is_some() {
                return a.newer();
            }
            if says.is_none() || says == a.says.as_ref() {
                if a.line.is_some() || a.tries >= TRIES {
                    return None;
                }
                tries = a.tries;
            }
        }
        // A mise shim must not install a missing version.
        let quiet = [("MISE_NOT_FOUND_AUTO_INSTALL", "0")];
        let a = Asked {
            at: at.to_path_buf(),
            sig,
            says: says.cloned(),
            line: hosts::version_with(at, ASK, &quiet),
            tries: tries + 1,
        };
        let found = a.newer();
        self.asked.retain(|a| a.at != at);
        self.asked.push(a);
        found
    }
}

/// Whether `p` is a version manager's shim for the install `own` is in:
/// `<data>/shims/ktb` and `<data>/installs/..`, as mise and asdf lay out.
fn shim_of(p: &Path, own: &Path) -> bool {
    let Some(data) = p
        .parent()
        .filter(|d| d.ends_with("shims"))
        .and_then(Path::parent)
    else {
        return false;
    };
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    real(own).starts_with(real(&data.join("installs")))
}
