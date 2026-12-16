//! Whether this server has been outlived: a host keeps the `ktb mcp` it
//! started for the whole session, so `ktb` may be updated under it. Asked
//! on every tool call, so it costs a few stats: what the files say is
//! read again only when a stat changed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ktesio_hosts as hosts;
use ktesio_model::{self as model, VERSION, newer};
use ktesio_store::{self as store, Store};
use serde_json::Value;

/// How many `ktb`s on PATH are watched: the first is what a host starts,
/// but a mise shim puts the version it runs before itself.
const ON_PATH: usize = 4;
/// How long a changed `ktb` may take to say its version.
const ASK: Duration = Duration::from_secs(2);

/// A newer `ktb` than this one, and what showed it.
#[derive(Debug, PartialEq)]
pub(crate) enum Outlived {
    /// Installed on this machine: its version, where it is, and this
    /// server's own binary.
    Binary(String, PathBuf, PathBuf),
    /// It wrote this repo's index.
    Index(String),
    /// It set this repo up, maybe on another machine: the stamp is
    /// committed. Nothing here says a newer `ktb` can be started.
    Stamp(String),
}

impl Outlived {
    fn what(&self) -> String {
        let ours = format!("this session's ktesio server is ktb {VERSION}");
        match self {
            Outlived::Binary(v, at, _) => format!(
                "ktb {v} is installed now ({}); {ours}. Restart the session.",
                at.display()
            ),
            Outlived::Index(v) => format!(
                "ktb {v} wrote this repo's index; {ours}. If `ktb --version` is older than {v}, run `ktb update`. Then restart the session."
            ),
            Outlived::Stamp(v) => format!(
                "ktb {v} last set this repo up; {ours}, and no newer one was found here. Run `ktb update` (or move the mise pin), then restart the session."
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
            Outlived::Binary(_, _, own) => {
                format!(
                    "To go on before that, run `ktb {tool} --json` in a shell. If a restarted session says this again, its host starts {}: update or remove that one.",
                    own.display()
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

/// What the server remembers between calls. The default one knows no
/// binaries, so it only reads the repo's own stamps.
#[derive(Default)]
pub(crate) struct Watch {
    path: Option<OsString>,
    /// This server's binary as it was when the server started.
    own: Option<(PathBuf, Option<Sig>)>,
    /// It and the `ktb`s on PATH, as they were when last asked.
    bins: Look,
    /// The version in the repo's stamps they were last asked for.
    asked: Option<String>,
    /// A newer one among them.
    found: Option<(String, PathBuf)>,
    stamp: Kept,
    index: Kept,
}

impl Watch {
    /// For a server that starts now.
    pub(crate) fn start() -> Watch {
        let mut w = Watch {
            path: std::env::var_os("PATH"),
            own: std::env::current_exe().ok().map(|p| {
                let s = sig(&p);
                (p, s)
            }),
            ..Watch::default()
        };
        w.bins = w.binaries();
        w
    }

    fn binaries(&self) -> Look {
        let env = hosts::Env {
            path: self.path.clone(),
            ..hosts::Env::default()
        };
        let own = self.own.as_ref().map(|(p, _)| p.clone());
        let mut path = env.which_all(hosts::MCP_CMD);
        path.retain(|p| own.as_ref() != Some(p));
        look(own.into_iter().chain(path.into_iter().take(ON_PATH)))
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
        let says = index.as_ref().or(stamp.as_ref());
        // Binaries are asked only when one changed, or when the repo first
        // names a newer ktb: one installed here may have written that.
        let same = self.bins.iter().all(|(p, s)| sig(p) == *s);
        if !same || says.is_some_and(|v| self.asked.as_ref() != Some(v)) {
            self.asked = says.cloned();
            self.ask();
        }
        let own = self.own.as_ref().map(|(p, _)| p.clone());
        self.found
            .clone()
            .map(|(v, at)| Outlived::Binary(v, at, own.unwrap_or_default()))
            .or(index.map(Outlived::Index))
            .or(stamp.map(Outlived::Stamp))
    }

    /// Ask each binary that is not this server's its version, up to the
    /// first newer one.
    fn ask(&mut self) {
        self.bins = self.binaries();
        let own = self.own.as_ref().and_then(|(_, s)| s.as_ref());
        self.found = self
            .bins
            .iter()
            .filter(|(_, s)| s.is_some() && s.as_ref() != own)
            .find_map(|(p, _)| {
                // A mise shim must not install a missing version.
                let quiet = [("MISE_NOT_FOUND_AUTO_INSTALL", "0")];
                let line = hosts::version_with(p, ASK, &quiet)?;
                let v = line.strip_prefix("ktb ")?.trim();
                newer(v, VERSION).then(|| (v.to_string(), p.clone()))
            });
    }
}
