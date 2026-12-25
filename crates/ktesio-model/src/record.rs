use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::newer;
use crate::util::{is_id_char, new_id};

pub const KTESIO_DIR: &str = ".ktesio";

/// Edge kinds a record may link with, as `rel:id`.
pub const RELS: &[&str] = &["implements", "depends_on", "touches", "verified_by"];

pub(crate) const MAX_TITLE: usize = 120;
pub(crate) const MAX_BODY: usize = 8 * 1024;
/// The most of a record file read: far over any valid record, and a bound
/// on what a committed giant or endless file costs.
const MAX_FILE: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Intent,
    Decision,
    Contract,
    Assumption,
    Question,
    Lesson,
    Control,
    /// A kind this build has no name for, in a record a newer `ktb` wrote
    /// ([`Record::newer`]). Not in [`Kind::ALL`], and never written.
    #[serde(skip_deserializing)]
    Unknown,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Intent,
        Kind::Decision,
        Kind::Contract,
        Kind::Assumption,
        Kind::Question,
        Kind::Lesson,
        Kind::Control,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Intent => "intent",
            Kind::Decision => "decision",
            Kind::Contract => "contract",
            Kind::Assumption => "assumption",
            Kind::Question => "question",
            Kind::Lesson => "lesson",
            Kind::Control => "control",
            Kind::Unknown => "unknown",
        }
    }

    /// Id prefix; also lets an id alone locate its folder.
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Intent => "int",
            Kind::Decision => "dec",
            Kind::Contract => "con",
            Kind::Assumption => "asm",
            Kind::Question => "qst",
            Kind::Lesson => "les",
            Kind::Control => "ctl",
            Kind::Unknown => "",
        }
    }

    /// Folder under `.ktesio/`.
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Intent => "intents",
            Kind::Decision => "decisions",
            Kind::Contract => "contracts",
            Kind::Assumption => "assumptions",
            Kind::Question => "questions",
            Kind::Lesson => "lessons",
            Kind::Control => "controls",
            Kind::Unknown => "",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        let p = id.get(..3)?;
        Kind::ALL.into_iter().find(|k| k.prefix() == p)
    }
}

/// TOML front matter of a record file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created: String,
    /// Edges as `rel:id`, rel one of [`RELS`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// Records this one replaces. Superseded state is derived from these
    /// links; the old file is never edited.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<String>,
    /// Repo paths (prefixes, `*` globs allowed) this record applies to.
    /// Packs for tasks touching them include it; check flags it when they change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Risk and topic tags, e.g. `money`, `security`, `migration`, `public-api`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// What a decision settles, as a short key; two active decisions on one
    /// subject are a contradiction.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// Where an imported record came from: `path#hash`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Work item in an issue tracker, e.g. `LIN-123`, `#45`, `AB#678`.
    #[serde(default, skip_serializing_if = "String::is_empty", rename = "ref")]
    pub tracker: String,
    /// Controls only: the command verify runs to enforce it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub check: String,
    /// Controls only: `error` (fails verify) or `warn`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub severity: String,
    /// Assumptions only: 0..=1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    /// Assumptions only: tasks allowed to build on it before it must be confirmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leash: Option<u32>,
}

/// A record file that failed to parse or validate: `(path, reason)`.
pub type Invalid = (String, String);

#[derive(Clone, Debug)]
pub struct Record {
    pub meta: Meta,
    pub body: String,
    /// Path relative to the repo root, `/`-separated.
    pub path: String,
    /// What a newer `ktb` wrote in it that this build does not know, each
    /// as a few words (``field `x` ``). Empty in a record read whole. One
    /// with any is never written anew from what was read
    /// ([`Repo::refuse_rewrite`]).
    pub newer: Vec<String>,
}

impl Record {
    /// [`Record::newer`] as a short list.
    pub fn unknown(&self) -> String {
        let more = match self.newer.len() {
            0..=3 => String::new(),
            n => format!(" and {} more", n - 3),
        };
        format!("{}{more}", self.newer[..self.newer.len().min(3)].join(", "))
    }
}

/// `+++\n<toml>\n+++\n<body>`. CRLF files are accepted.
pub fn parse(text: &str) -> Result<(Meta, String)> {
    let owned;
    let text = if text.contains('\r') {
        owned = text.replace("\r\n", "\n");
        owned.as_str()
    } else {
        text
    };
    let (front, body) = split(text)?;
    let meta: Meta = toml::from_str(front).map_err(|e| Error::usage(e.message().to_string()))?;
    Ok((meta, body.trim().to_string()))
}

/// A record file's front matter and body, its line ends `\n`.
pub(crate) fn split(text: &str) -> Result<(&str, &str)> {
    let rest = text
        .strip_prefix("+++\n")
        .ok_or_else(|| Error::usage("missing +++ front matter"))?;
    match rest.find("\n+++") {
        Some(i) => {
            let after = &rest[i + 4..];
            if !(after.is_empty() || after.starts_with('\n')) {
                return Err(Error::usage("front matter must close with a +++ line"));
            }
            Ok((&rest[..=i], after.strip_prefix('\n').unwrap_or(after)))
        }
        None => Err(Error::usage("unclosed +++ front matter")),
    }
}

pub fn render(meta: &Meta, body: &str) -> String {
    let front = toml::to_string(meta).expect("meta serializes");
    let mut s = String::with_capacity(front.len() + body.len() + 12);
    s.push_str("+++\n");
    s.push_str(&front);
    s.push_str("+++\n");
    let body = body.trim();
    if !body.is_empty() {
        s.push('\n');
        s.push_str(body);
        s.push('\n');
    }
    s
}

pub fn valid_id(id: &str) -> bool {
    Kind::from_id(id).is_some() && well_formed(id)
}

/// Whether `id` has the shape of a record id, its prefix a kind's or not.
pub fn well_formed(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 10
        && b[..3].iter().all(u8::is_ascii_lowercase)
        && b[3] == b'-'
        && b[4..].iter().copied().all(is_id_char)
}

/// Superseded id -> the live record it now stands for, following the
/// `supersedes` chain (restated, rewritten, re-imported). A link names a
/// record as it was when written; readers follow it here. Of two records
/// that supersede the same one, the newer (created, then id) is followed.
/// A chain that ends in a cycle has no live head and is left out.
pub fn heads<'a>(
    records: impl IntoIterator<Item = &'a Record>,
) -> std::collections::HashMap<String, String> {
    heads_from_edges(records.into_iter().filter_map(|r| {
        (!r.meta.supersedes.is_empty()).then_some((
            r.meta.id.as_str(),
            r.meta.created.as_str(),
            r.meta.supersedes.as_slice(),
        ))
    }))
}

pub(crate) fn heads_from_edges<'a>(
    edges: impl IntoIterator<Item = (&'a str, &'a str, &'a [String])>,
) -> std::collections::HashMap<String, String> {
    use std::collections::{HashMap, HashSet};
    let mut next: HashMap<&str, (&str, &str)> = HashMap::new();
    for (id, created, supersedes) in edges {
        for old in supersedes {
            let newer = next
                .get(old.as_str())
                .is_none_or(|&(c, i)| (c, i) < (created, id));
            if newer && old != id {
                next.insert(old.as_str(), (created, id));
            }
        }
    }
    let mut out = HashMap::new();
    for &old in next.keys() {
        let mut at = old;
        let mut seen = HashSet::from([old]);
        let live = loop {
            match next.get(at) {
                Some(&(_, id)) if !seen.insert(id) => break None,
                Some(&(_, id)) => at = id,
                None => break Some(at),
            }
        };
        if let Some(head) = live {
            out.insert(old.to_string(), head.to_string());
        }
    }
    out
}

/// The link `rel:id` with `id` read as its live head ([`heads`]).
pub fn follow(link: &str, heads: &std::collections::HashMap<String, String>) -> String {
    match link.split_once(':') {
        Some((rel, id)) if heads.contains_key(id) => format!("{rel}:{}", heads[id]),
        _ => link.to_string(),
    }
}

/// A title made to fit: its first line, cut at a word to [`MAX_TITLE`]
/// bytes and ended with `...` when it was longer. The second value is what
/// was left over (the cut-off part, led by `...`, then any further lines),
/// for the caller to open the body with.
pub fn fit_title(title: &str) -> (String, String) {
    let t = title.trim();
    let (line, more) = match t.split_once('\n') {
        Some((l, m)) => (l.trim_end(), m.trim()),
        None => (t, ""),
    };
    if line.len() <= MAX_TITLE {
        return (line.to_string(), more.to_string());
    }
    let mut e = MAX_TITLE - 3;
    while !line.is_char_boundary(e) {
        e -= 1;
    }
    // A word boundary, unless that would throw away most of the line.
    if let Some(i) = line[..e]
        .rfind(char::is_whitespace)
        .filter(|&i| i > MAX_TITLE / 2)
    {
        e = i;
    }
    let mut rest = format!("...{}", line[e..].trim_start());
    if !more.is_empty() {
        rest.push('\n');
        rest.push_str(more);
    }
    (format!("{}...", line[..e].trim_end()), rest)
}

/// `body` with each of its own status lines (`Status: x`, `**Status:** x`
/// or `**Status**: x`, as import and BMAD story files write them; none in
/// a code fence) set to `state`, and how many there were. The whole value
/// after the label is replaced: a note there (`in-progress (tasks.md 2/3)`)
/// was about the old state. An empty `state` blanks them, so two bodies that
/// differ only in status compare equal.
pub fn set_status(body: &str, state: &str) -> (String, usize) {
    let mut out = String::with_capacity(body.len());
    let mut n = 0;
    // The fence that is open: only a line opening with the same marker
    // closes it.
    let mut fence: Option<&str> = None;
    for piece in body.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        let t = line.trim_start();
        if let Some(m) = ["```", "~~~"].into_iter().find(|m| t.starts_with(m)) {
            fence = match fence {
                None => Some(m),
                Some(open) if open == m => None,
                open => open,
            };
        }
        let label = ["Status:", "**Status:**", "**Status**:"]
            .into_iter()
            .find(|l| t.starts_with(l));
        match label {
            Some(l) if fence.is_none() => {
                n += 1;
                out.push_str(&line[..line.len() - t.len()]);
                out.push_str(l);
                if !state.is_empty() {
                    out.push(' ');
                    out.push_str(state);
                }
                out.push_str(&piece[line.len()..]);
            }
            _ => out.push_str(piece),
        }
    }
    (out, n)
}

/// Whether two bodies are the same but for the values of their status
/// lines ([`set_status`]). For records, `moves::same_intent` also leaves
/// out the `Moved:` line a status move adds.
pub fn same_but_status(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let (s, _) = set_status(s, "");
        s.trim_end().to_string()
    };
    a == b || norm(a) == norm(b)
}

/// How to bring a record under [`MAX_BODY`]: a restatement drops history its
/// chain keeps, and what stands alone moves to a record this one depends on.
fn split_hint(meta: &Meta) -> String {
    let restated = if meta.supersedes.is_empty() {
        ""
    } else {
        "A restatement needs only what is true now: the records it supersedes keep the history. "
    };
    let rest = match meta.kind {
        Kind::Intent => {
            "Move sections and their checks into intents this one links with depends_on, as a goal holds its parts.".to_string()
        }
        k => format!(
            "Move a part that stands alone into its own {} with the same paths, and link this one to it with depends_on.",
            k.as_str()
        ),
    };
    format!("{restated}{rest}")
}

/// The entry of [`RELS`] an unknown relation nearly spells: the same but
/// for case or `-`, or one that starts the other (`implement`, `depends`).
fn closest_rel(rel: &str) -> Option<&'static str> {
    let g = rel.to_ascii_lowercase().replace('-', "_");
    RELS.iter()
        .copied()
        .find(|r| *r == g || (g.len() >= 4 && (r.starts_with(g.as_str()) || g.starts_with(r))))
}

/// Format rules, independent of other records.
pub fn validate(meta: &Meta, body: &str) -> Result<()> {
    rules(meta, body, false)
}

/// [`validate`]; with `newer`, for a record a newer `ktb` wrote: a kind, a
/// relation and an id prefix may be ones this build does not have.
pub(crate) fn rules(meta: &Meta, body: &str, newer: bool) -> Result<()> {
    let bad = |m: String| Err(Error::usage(format!("{}: {m}", meta.id)));
    let an_id = |id: &str| valid_id(id) || (newer && well_formed(id));
    let a_rel = |rel: &str| RELS.contains(&rel) || (newer && !rel.is_empty());
    let unknown = newer && meta.kind == Kind::Unknown;
    if !an_id(&meta.id) || (!unknown && Kind::from_id(&meta.id) != Some(meta.kind)) {
        return bad(format!(
            "id must be {}-<6 base32 chars>",
            meta.kind.prefix()
        ));
    }
    let t = meta.title.trim();
    if t.len() > MAX_TITLE {
        return bad(format!(
            "title is {} bytes, {} over the {MAX_TITLE} allowed",
            t.len(),
            t.len() - MAX_TITLE
        ));
    }
    if t.is_empty() || t.contains('\n') {
        return bad(format!("title must be one line of 1..={MAX_TITLE} bytes"));
    }
    if body.len() > MAX_BODY {
        return bad(format!(
            "body over {MAX_BODY} bytes ({} bytes). {}",
            body.len(),
            split_hint(meta)
        ));
    }
    for l in &meta.links {
        match l.split_once(':') {
            Some((rel, id)) if a_rel(rel) && an_id(id) => {}
            Some((rel, _)) if !rel.is_empty() && !RELS.contains(&rel) => {
                let near = closest_rel(rel)
                    .map(|r| format!(" (closest: {r})"))
                    .unwrap_or_default();
                return bad(format!(
                    "link {l:?}: unknown relation {rel:?}{near}; use one of {}",
                    RELS.join(", ")
                ));
            }
            _ => {
                return bad(format!(
                    "link {l:?} must be rel:id, rel in {}",
                    RELS.join("|")
                ));
            }
        }
    }
    if let Some(s) = meta.supersedes.iter().find(|s| !an_id(s) || **s == meta.id) {
        return bad(format!("supersedes {s:?} is not another record id"));
    }
    if let Some(p) = meta
        .paths
        .iter()
        .find(|p| p.is_empty() || p.starts_with('/') || p.contains("..") || p.contains('\\'))
    {
        return bad(format!(
            "path {p:?} must be repo-relative with / separators"
        ));
    }
    if let Some(t) = meta
        .tags
        .iter()
        .find(|t| t.is_empty() || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return bad(format!("tag {t:?} must be [a-z0-9-]"));
    }
    if unknown {
        // Which fields its kind takes is not known here.
        return Ok(());
    }
    if !matches!(meta.severity.as_str(), "" | "error" | "warn") {
        return bad("severity must be error or warn".into());
    }
    if meta.kind != Kind::Control && !(meta.check.is_empty() && meta.severity.is_empty()) {
        return bad("check and severity are for controls only".into());
    }
    let is_asm = meta.kind == Kind::Assumption;
    match (is_asm, meta.confidence, meta.leash) {
        (true, Some(c), Some(l)) if (0.0..=1.0).contains(&c) && l >= 1 => Ok(()),
        (true, ..) => bad("assumption needs confidence 0..=1 and leash >= 1".into()),
        (false, None, None) => Ok(()),
        (false, ..) => bad("confidence and leash are for assumptions only".into()),
    }
}

/// Whether a kind's folder resolves outside the repo (canonical `root`)
/// through a link, `.ktesio` or the folder itself: it holds none of the
/// repo's records.
fn linked_out(dir: &Path, root: Option<&Path>) -> bool {
    root.zip(fs::canonicalize(dir).ok())
        .is_some_and(|(r, d)| !d.starts_with(r))
}

/// A repo with a `.ktesio/` folder. Reads are lazy: nothing is opened
/// until an operation needs it. `load` keeps what it parsed, per kind, for
/// as long as the folder's files stay as they were; clones share it.
#[derive(Clone)]
pub struct Repo {
    pub root: PathBuf,
    cache: Arc<Cache>,
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repo")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

/// What `load` kept, and how many files it parsed.
#[derive(Default)]
struct Cache {
    kinds: Mutex<HashMap<Kind, Arc<Loaded>>>,
    /// Kinds whose next load must bypass the on-disk cache (set by `forget`).
    bypass_disk: Mutex<Vec<Kind>>,
    parsed: AtomicUsize,
}

/// One kind's records as `load` parsed them, and the listing they were
/// parsed from. `trusted` is false when the listing cannot tell a later
/// edit apart: a symlink, or a file whose times are whole seconds and less
/// than [`RACY`] old when listed.
struct Loaded {
    stamp: Stamp,
    trusted: bool,
    stamp_text: String,
    at_secs: u64,
    at_nanos: u32,
    ok: Vec<Record>,
    ok_entries: Vec<(Entry, Record)>,
    bad: Vec<Invalid>,
}

/// Result of the fast `recall <id>` path.
pub(crate) struct Recalled {
    pub(crate) records: Vec<Record>,
    pub(crate) missing: Vec<String>,
    pub(crate) superseded: std::collections::HashSet<String>,
    pub(crate) heads: HashMap<String, String>,
}

pub(crate) struct StatusRecords {
    pub(crate) records: Vec<Record>,
    pub(crate) open_assumptions: usize,
    pub(crate) open_questions: usize,
    pub(crate) bad: Vec<Invalid>,
}

/// A file whose whole-second time is this close to its listing may still
/// change within that second unseen, as git's racy-index rule has it.
const RACY: Duration = Duration::from_secs(2);

/// One `.md` entry of a kind folder as its listing shows it, not following
/// a symlink: name, size, modified time and, on unix, inode and change
/// time (nanoseconds included), which every write moves.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) len: u64,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) ino: u64,
    pub(crate) changed: (i64, i64),
    pub(crate) link: bool,
    pub(crate) is_file: bool,
    pub(crate) dev: u64,
}

/// A kind folder's entries sorted by name; `None` when it does not exist.
type Stamp = Option<Vec<Entry>>;

impl Entry {
    pub(crate) fn from_meta(name: String, m: &fs::Metadata) -> Entry {
        Self::of(name, m)
    }

    fn of(name: String, m: &fs::Metadata) -> Entry {
        #[cfg(unix)]
        let (ino, changed, dev) = {
            use std::os::unix::fs::MetadataExt;
            (m.ino(), (m.ctime(), m.ctime_nsec()), m.dev())
        };
        #[cfg(not(unix))]
        let (ino, changed, dev) = (0, (0, 0), 0);
        Entry {
            name,
            len: m.len(),
            modified: m.modified().ok(),
            ino,
            changed,
            link: m.file_type().is_symlink(),
            is_file: m.file_type().is_file(),
            dev,
        }
    }

    /// Its times leave a later same-size edit unseen: a time (modified, or
    /// changed on unix) in whole seconds and within [`RACY`] of `now`. A
    /// file with no modified time is never trusted.
    pub(crate) fn racy(&self, now: SystemTime) -> bool {
        let whole_and_near = |t: SystemTime| {
            let whole = t
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() == 0)
                .unwrap_or(true);
            whole && now.duration_since(t).map(|d| d < RACY).unwrap_or(true)
        };
        let changed = (self.changed != (0, 0)).then(|| {
            SystemTime::UNIX_EPOCH
                + Duration::new(
                    u64::try_from(self.changed.0).unwrap_or(0),
                    u32::try_from(self.changed.1).unwrap_or(0),
                )
        });
        self.modified.is_none_or(whole_and_near) || changed.is_some_and(whole_and_near)
    }

    /// Whether this entry's times are racy relative to a cache written at
    /// `(written_secs, written_nanos)`: a whole-second time in the same second
    /// (or later), or a sub-second time at or after the cache write instant.
    pub(crate) fn racy_for_cache(&self, written_secs: u64, written_nanos: u32) -> bool {
        let Some(m) = self.modified else {
            return true;
        };
        let Ok(d) = m.duration_since(SystemTime::UNIX_EPOCH) else {
            return true;
        };
        let (m_secs, m_nanos) = (d.as_secs(), d.subsec_nanos());
        let m_racy = if m_nanos == 0 {
            m_secs >= written_secs
        } else {
            (m_secs, m_nanos) >= (written_secs, written_nanos)
        };
        if m_racy {
            return true;
        }
        if self.changed != (0, 0) {
            let (c_secs, c_nanos) = self.changed;
            let (w_secs, w_nanos) = (written_secs as i64, written_nanos as i64);
            let c_racy = if c_nanos == 0 {
                c_secs >= w_secs
            } else {
                (c_secs, c_nanos) >= (w_secs, w_nanos)
            };
            if c_racy {
                return true;
            }
        }
        false
    }
}

fn is_symlink(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

impl Repo {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Repo {
            root: root.into(),
            cache: Arc::default(),
        }
    }

    /// Drop what `load` kept, so the next one parses every file again.
    pub fn forget(&self) {
        if let Ok(mut l) = self.cache.kinds.lock() {
            l.clear();
        }
        if let Ok(mut b) = self.cache.bypass_disk.lock() {
            for k in Kind::ALL {
                if !b.contains(&k) {
                    b.push(k);
                }
            }
        }
    }

    fn take_bypass(&self, k: Kind) -> bool {
        if let Ok(mut b) = self.cache.bypass_disk.lock()
            && let Some(pos) = b.iter().position(|&x| x == k)
        {
            b.swap_remove(pos);
            return true;
        }
        false
    }

    /// How many record files this `Repo` and its clones have parsed.
    #[doc(hidden)]
    pub fn parsed(&self) -> usize {
        self.cache.parsed.load(Ordering::Relaxed)
    }

    /// The `.md` entries of a record folder, sorted by name.
    fn stamp(&self, dir: &Path) -> Result<Stamp> {
        let rd = match fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for ent in rd {
            let ent = ent?;
            let Ok(name) = ent.file_name().into_string() else {
                continue;
            };
            if !name.ends_with(".md") {
                continue;
            }
            match ent.metadata() {
                Ok(m) => out.push(Entry::of(name, &m)),
                // Gone since the listing.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            }
        }
        out.sort_unstable();
        Ok(Some(out))
    }

    /// The listings of the record folders of `kinds` as text: each `.md`
    /// entry's name, size, modified time and, on unix, inode and change
    /// time, so another process can tell no record changed without parsing
    /// one (the index sync keeps a hash of it). `None` when the listing
    /// cannot tell a later edit apart: `.ktesio` or a kind folder is a
    /// symlink, or an entry is a symlink or has a racy time.
    pub fn listing(&self, kinds: &[Kind]) -> Result<Option<String>> {
        let now = SystemTime::now();
        let link = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
        if link(&self.root.join(KTESIO_DIR)) {
            return Ok(None);
        }
        let mut out = String::new();
        let list = |out: &mut String, dir: &str, stamp: &[Entry]| {
            for e in stamp {
                if e.link || e.racy(now) {
                    return false;
                }
                let mt = e
                    .modified
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push_str(&format!(
                    "{dir}/{}\t{}\t{mt}\t{}\t{}.{}\n",
                    e.name, e.len, e.ino, e.changed.0, e.changed.1
                ));
            }
            true
        };
        let mut seen: Vec<Kind> = Vec::new();
        for &k in kinds {
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            if link(&self.kind_dir(k)) {
                return Ok(None);
            }
            let Some(stamp) = self.stamp(&self.kind_dir(k))? else {
                out.push_str(&format!("{} -\n", k.dir()));
                continue;
            };
            if !list(&mut out, k.dir(), &stamp) {
                return Ok(None);
            }
        }
        // Whether a record this build does not know whole loads hangs on
        // the stamp, so a newer one is part of the listing.
        if let Some(v) = crate::stamp_newer(&self.root) {
            for (dir, stamp) in self.foreign_dirs() {
                if !list(&mut out, &dir, &stamp) {
                    return Ok(None);
                }
            }
            out.push_str(&format!("newer {v}\n"));
        }
        Ok(Some(out))
    }

    /// Kind `k`'s records, reusing unchanged entries from memory or from
    /// `.ktesio/cache/records-<kind>` and parsing only edited, new, symlinked
    /// or racy entries.
    fn load_kind(&self, k: Kind, stamp_text: &str, folder_linked: bool) -> Result<Arc<Loaded>> {
        let now = SystemTime::now();
        let stamp = self.stamp(&self.kind_dir(k))?;
        let bypass = self.take_bypass(k);
        self.load_kind_with_stamp(k, stamp, stamp_text, folder_linked, bypass, now)
    }

    fn load_kind_with_stamp(
        &self,
        k: Kind,
        stamp: Stamp,
        stamp_text: &str,
        folder_linked: bool,
        bypass: bool,
        now: SystemTime,
    ) -> Result<Arc<Loaded>> {
        let prev = if !bypass && !folder_linked {
            self.cache
                .kinds
                .lock()
                .ok()
                .and_then(|m| m.get(&k).cloned())
        } else {
            None
        };
        if let Some(l) = &prev
            && l.trusted
            && l.stamp == stamp
            && l.stamp_text == stamp_text
        {
            return Ok(l.clone());
        }
        let Some(entries) = stamp.as_deref() else {
            let l = Arc::new(Loaded {
                stamp: None,
                trusted: !folder_linked,
                stamp_text: stamp_text.to_string(),
                at_secs: 0,
                at_nanos: 0,
                ok: Vec::new(),
                ok_entries: Vec::new(),
                bad: Vec::new(),
            });
            if !folder_linked && let Ok(mut m) = self.cache.kinds.lock() {
                m.insert(k, l.clone());
            }
            return Ok(l);
        };

        let prev_match = prev.as_ref().filter(|l| l.stamp_text == stamp_text);
        let disk = if !bypass && !folder_linked && prev_match.is_none() {
            crate::rec_cache::read(&self.root, k, stamp_text)
        } else {
            None
        };

        let mut ok = Vec::with_capacity(entries.len());
        let mut ok_entries = Vec::with_capacity(entries.len());
        let mut bad = Vec::new();
        let mut any_parsed = false;
        let newer_v = crate::version::stamp_newer_from(stamp_text);

        let mut pi = 0usize;
        let mut di = 0usize;
        for e in entries {
            let can_reuse = !bypass && !folder_linked && !e.link && e.is_file && !e.racy(now);
            let mut reused: Option<Record> = None;

            if can_reuse && let Some(pm) = prev_match {
                while pi < pm.ok_entries.len() && pm.ok_entries[pi].0.name < e.name {
                    pi += 1;
                }
                if let Some((pe, rec)) = pm.ok_entries.get(pi)
                    && pe == e
                    && !e.racy_for_cache(pm.at_secs, pm.at_nanos)
                {
                    reused = Some(rec.clone());
                }
            } else if can_reuse && let Some(dc) = &disk {
                while di < dc.entries.len() && dc.entries[di].name < e.name {
                    di += 1;
                }
                if let Some(ce) = dc.entries.get(di)
                    && ce.matches(e)
                    && !e.racy_for_cache(dc.written_secs, dc.written_nanos)
                {
                    reused = dc.decode_record(ce);
                }
            }

            if let Some(rec) = reused {
                ok_entries.push((e.clone(), rec.clone()));
                ok.push(rec);
                continue;
            }

            any_parsed = true;
            let name = e.name.strip_suffix(".md").unwrap_or(&e.name);
            let rel = Self::rel(k, name);
            let text = match self.read_entry(&rel, e) {
                Ok(t) => t,
                // Not a regular file in the repo, or over the bound.
                Err(err) if err.kind() == std::io::ErrorKind::InvalidInput => {
                    bad.push((rel, err.to_string()));
                    continue;
                }
                // A symlink to nothing is said; a file gone since the
                // listing is left to the next load.
                Err(err) if err.kind() == std::io::ErrorKind::NotFound && e.link => {
                    bad.push((rel, "gone, or a link to nothing".to_string()));
                    continue;
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                // A link loop, a link through a file, no permission: this
                // file is unreadable, the others are not.
                Err(err) => {
                    bad.push((rel, err.to_string()));
                    continue;
                }
            };
            self.cache.parsed.fetch_add(1, Ordering::Relaxed);
            let parsed = parse(&text).and_then(|(m, b)| {
                validate(&m, &b)?;
                if m.id != name || m.kind != k {
                    return Err(Error::usage("id or kind does not match its file path"));
                }
                Ok((m, b, Vec::new()))
            });
            let parsed = parsed.or_else(|e| {
                newer_v
                    .as_ref()
                    .and_then(|_| newer::read(&text))
                    .filter(|(m, ..)| m.id == name && (m.kind == k || m.kind == Kind::Unknown))
                    .ok_or_else(|| newer::hint(e))
            });
            match parsed {
                Ok((meta, body, newer)) => {
                    let rec = Record {
                        meta,
                        body,
                        path: rel,
                        newer,
                    };
                    if !e.link && e.is_file && e.modified.is_some() {
                        ok_entries.push((e.clone(), rec.clone()));
                    }
                    ok.push(rec);
                }
                Err(e) => bad.push((rel, e.msg().to_string())),
            }
        }

        let need_write = !folder_linked
            && match (prev_match, &disk) {
                (Some(pm), _) => any_parsed || pm.ok_entries.len() != ok_entries.len(),
                (None, Some(dc)) => any_parsed || dc.entries.len() != ok_entries.len(),
                (None, None) => !ok_entries.is_empty(),
            };
        if need_write {
            crate::rec_cache::write(&self.root, k, stamp_text, now, &ok_entries);
        }

        let (at_secs, at_nanos) = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or((0, 0), |d| (d.as_secs(), d.subsec_nanos()));
        let trusted = !folder_linked && entries.iter().all(|e| !e.link && !e.racy(now));
        let l = Arc::new(Loaded {
            stamp,
            trusted,
            stamp_text: stamp_text.to_string(),
            at_secs,
            at_nanos,
            ok,
            ok_entries,
            bad,
        });
        if !folder_linked && let Ok(mut m) = self.cache.kinds.lock() {
            m.insert(k, l.clone());
        }
        Ok(l)
    }

    /// Walk up from `start` to the nearest folder holding `ktesio.toml`,
    /// stopping at the enclosing git repo's root: a clone inside another
    /// Ktesio Build repo is its own repo, never part of the outer one.
    pub fn discover(start: &Path) -> Result<Repo> {
        let mut dir = Some(start);
        while let Some(d) = dir {
            if d.join(crate::CONFIG_FILE).is_file() {
                return Ok(Repo::new(d));
            }
            if d.join(".git").exists() {
                break;
            }
            dir = d.parent();
        }
        Err(Error::env(
            "not a Ktesio Build repo (no ktesio.toml); run `ktb init`",
        ))
    }

    pub fn kind_dir(&self, k: Kind) -> PathBuf {
        self.root.join(KTESIO_DIR).join(k.dir())
    }

    fn rel(k: Kind, id: &str) -> String {
        format!("{KTESIO_DIR}/{}/{id}.md", k.dir())
    }

    /// O(1): the id names its folder and file.
    pub fn get(&self, id: &str) -> Result<Option<Record>> {
        let Some(k) = Kind::from_id(id).filter(|_| valid_id(id)) else {
            return Ok(None);
        };
        let rel = Self::rel(k, id);
        if linked_out(
            &self.kind_dir(k),
            fs::canonicalize(&self.root).ok().as_deref(),
        ) {
            return Err(Error::usage(format!("{rel}: a link out of the repo")));
        }
        match self.read(&self.root.join(&rel)) {
            Ok(t) => {
                let whole = parse(&t);
                let fine = whole.as_ref().is_ok_and(|(m, b)| validate(m, b).is_ok());
                let part = (!fine && crate::stamp_newer(&self.root).is_some())
                    .then(|| newer::read(&t))
                    .flatten();
                let (meta, body, newer) = match (part, whole) {
                    (Some(p), _) => p,
                    (None, Ok((m, b))) => (m, b, Vec::new()),
                    (None, Err(e)) => {
                        return Err(Error::usage(format!("{rel}: {}", newer::hint(e))));
                    }
                };
                Ok(Some(Record {
                    meta,
                    body,
                    path: rel,
                    newer,
                }))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => {
                Err(Error::usage(format!("{rel}: {e}")))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// A record file's text: a regular file in the repo ([`crate::repo_file`])
    /// of at most [`MAX_FILE`] bytes, in UTF-8; anything else is an
    /// `InvalidInput` error.
    fn read(&self, path: &Path) -> std::io::Result<String> {
        let b = crate::util::read_repo_file(&self.root, path, MAX_FILE)?;
        String::from_utf8(b)
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not UTF-8"))
    }

    /// Read a record file using metadata already gathered by [`Self::stamp`],
    /// skipping the duplicate `lstat` for regular non-symlink entries.
    fn read_entry(&self, rel: &str, e: &Entry) -> std::io::Result<String> {
        let path = self.root.join(rel);
        if e.link {
            return self.read(&path);
        }
        if !e.is_file {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        #[cfg(unix)]
        let dev_ino = Some((e.dev, e.ino));
        #[cfg(not(unix))]
        let dev_ino = None;
        let b = crate::util::read_regular_file(&path, MAX_FILE, e.len, dev_ino)?;
        String::from_utf8(b)
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not UTF-8"))
    }

    /// The folders under `.ktesio/` that may hold records of kinds this
    /// build does not have, each with its listing: none unless the repo's
    /// stamp names a newer `ktb`.
    fn foreign_dirs(&self) -> Vec<(String, Vec<Entry>)> {
        if crate::stamp_newer(&self.root).is_none() {
            return Vec::new();
        }
        let dir = self.root.join(KTESIO_DIR);
        let mut names: Vec<String> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != "cache" && !Kind::ALL.iter().any(|k| k.dir() == n))
            .collect();
        names.sort_unstable();
        names
            .into_iter()
            .filter_map(|n| {
                let mut l = self.stamp(&dir.join(&n)).ok()??;
                l.retain(|e| e.name.strip_suffix(".md").is_some_and(newer::foreign_id));
                (!l.is_empty()).then_some((n, l))
            })
            .collect()
    }

    /// The records of kinds this build does not have, in a repo a newer
    /// `ktb` set up: what they supersede is superseded. One that does not
    /// read is left to the `ktb` that knows its kind.
    fn foreign(&self, base: Option<&Path>, stamp_text: &str) -> Vec<Record> {
        if crate::version::stamp_newer_from(stamp_text).is_none()
            || linked_out(&self.root.join(KTESIO_DIR), base)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (dir, list) in self.foreign_dirs() {
            for e in list {
                let path = format!("{KTESIO_DIR}/{dir}/{}", e.name);
                let Ok(text) = self.read_entry(&path, &e) else {
                    continue;
                };
                if let Some((meta, body, newer)) = newer::read(&text)
                    && meta.kind == Kind::Unknown
                    && e.name.strip_suffix(".md") == Some(&meta.id)
                {
                    out.push(Record {
                        meta,
                        body,
                        path,
                        newer,
                    });
                }
            }
        }
        out
    }

    /// Fast path for `recall <id>`: uses O(1) direct directory-stamp +
    /// single-file lookup on warm caches without `read_dir` or per-record
    /// `lstat`, and inspects only the kinds needed for the requested ids and
    /// their linked targets. Falls back cleanly on cold, changed, or unknown-
    /// prefix lookups.
    pub(crate) fn recall_ids(&self, ids: &[String]) -> Result<Recalled> {
        use std::collections::HashSet;
        let stamp_text = crate::stamp_text(&self.root);
        let base = fs::canonicalize(&self.root).ok();
        let ktesio_linked = is_symlink(&self.root.join(KTESIO_DIR));
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut found: HashMap<String, Record> = HashMap::new();
        let mut sup_edges: Vec<(String, String, Vec<String>)> = Vec::new();
        let mut visited: HashSet<Kind> = HashSet::new();

        let unknown_prefix = ids.iter().any(|id| Kind::from_id(id).is_none());
        let mut queue: Vec<Kind> = if unknown_prefix {
            Kind::ALL.to_vec()
        } else {
            let mut ks = Vec::new();
            for id in ids {
                if let Some(k) = Kind::from_id(id) {
                    if !ks.contains(&k) {
                        ks.push(k);
                    }
                    // Decisions can supersede assumptions and dropped intents.
                    if matches!(k, Kind::Assumption | Kind::Intent) && !ks.contains(&Kind::Decision)
                    {
                        ks.push(Kind::Decision);
                    }
                }
            }
            ks
        };

        let mut qi = 0;
        while qi < queue.len() {
            let k = queue[qi];
            qi += 1;
            if !visited.insert(k) {
                continue;
            }
            let dir = self.kind_dir(k);
            if linked_out(&dir, base.as_deref()) {
                continue;
            }
            let folder_linked = ktesio_linked || is_symlink(&dir);
            let now = SystemTime::now();
            let bypass = self.take_bypass(k);
            let kind_wanted: Vec<&str> = ids
                .iter()
                .map(String::as_str)
                .filter(|id| unknown_prefix || Kind::from_id(id) == Some(k))
                .collect();

            // Fast path 0: O(1)-syscall direct cache lookup (dir stat + single-file stat).
            if !bypass
                && !folder_linked
                && let Some((picked, sups)) = crate::rec_cache::lookup_direct(
                    &self.root,
                    k,
                    &stamp_text,
                    &dir,
                    &kind_wanted,
                    now,
                )
            {
                for s in sups {
                    sup_edges.push((s.id, s.created, s.supersedes));
                }
                for rec in picked {
                    for l in &rec.meta.links {
                        if let Some((_, tid)) = l.split_once(':')
                            && let Some(tk) = Kind::from_id(tid)
                        {
                            if !visited.contains(&tk) && !queue.contains(&tk) {
                                queue.push(tk);
                            }
                            if matches!(tk, Kind::Assumption | Kind::Intent)
                                && !visited.contains(&Kind::Decision)
                                && !queue.contains(&Kind::Decision)
                            {
                                queue.push(Kind::Decision);
                            }
                        }
                    }
                    found.insert(rec.meta.id.clone(), rec);
                }
                continue;
            }

            let stamp = self.stamp(&dir)?;
            let Some(entries) = stamp else {
                continue;
            };

            // Fast path A: warm in-memory kind cache (no cloning of other records).
            if !bypass && !folder_linked {
                let mem = self
                    .cache
                    .kinds
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&k).cloned());
                if let Some(l) = mem
                    && l.trusted
                    && l.stamp.as_deref() == Some(entries.as_slice())
                    && l.stamp_text == stamp_text
                {
                    for r in &l.ok {
                        if !r.meta.supersedes.is_empty() {
                            sup_edges.push((
                                r.meta.id.clone(),
                                r.meta.created.clone(),
                                r.meta.supersedes.clone(),
                            ));
                        }
                        if wanted.contains(r.meta.id.as_str()) {
                            for l in &r.meta.links {
                                if let Some((_, tid)) = l.split_once(':')
                                    && let Some(tk) = Kind::from_id(tid)
                                    && !visited.contains(&tk)
                                    && !queue.contains(&tk)
                                {
                                    queue.push(tk);
                                }
                            }
                            found.insert(r.meta.id.clone(), r.clone());
                        }
                    }
                    continue;
                }
            }

            // Fast path B: warm disk cache matching every entry in the folder.
            if !bypass
                && !folder_linked
                && let Some(dc) = crate::rec_cache::read(&self.root, k, &stamp_text)
                && dc.entries.len() == entries.len()
                && entries.iter().zip(&dc.entries).all(|(e, ce)| {
                    !e.link
                        && e.is_file
                        && !e.racy(now)
                        && ce.matches(e)
                        && !e.racy_for_cache(dc.written_secs, dc.written_nanos)
                })
            {
                let mut decoded_ok = true;
                let mut picked = Vec::new();
                for ce in &dc.entries {
                    let id = ce.name.strip_suffix(".md").unwrap_or(&ce.name);
                    if wanted.contains(id) {
                        match dc.decode_record(ce) {
                            Some(rec) => picked.push(rec),
                            None => {
                                decoded_ok = false;
                                break;
                            }
                        }
                    }
                }
                if decoded_ok {
                    for s in dc.supersedes {
                        sup_edges.push((s.id, s.created, s.supersedes));
                    }
                    for rec in picked {
                        for l in &rec.meta.links {
                            if let Some((_, tid)) = l.split_once(':')
                                && let Some(tk) = Kind::from_id(tid)
                                && !visited.contains(&tk)
                                && !queue.contains(&tk)
                            {
                                queue.push(tk);
                            }
                        }
                        found.insert(rec.meta.id.clone(), rec);
                    }
                    continue;
                }
            }

            // Fallback: cold cache or edited/racy/bad entry in this kind.
            let l = self.load_kind_with_stamp(
                k,
                Some(entries),
                &stamp_text,
                folder_linked,
                bypass,
                now,
            )?;
            for r in &l.ok {
                if !r.meta.supersedes.is_empty() {
                    sup_edges.push((
                        r.meta.id.clone(),
                        r.meta.created.clone(),
                        r.meta.supersedes.clone(),
                    ));
                }
                if wanted.contains(r.meta.id.as_str()) {
                    for l in &r.meta.links {
                        if let Some((_, tid)) = l.split_once(':')
                            && let Some(tk) = Kind::from_id(tid)
                            && !visited.contains(&tk)
                            && !queue.contains(&tk)
                        {
                            queue.push(tk);
                        }
                    }
                    found.insert(r.meta.id.clone(), r.clone());
                }
            }
        }

        if unknown_prefix || ids.iter().any(|id| !found.contains_key(id)) {
            for r in self.foreign(base.as_deref(), &stamp_text) {
                if !r.meta.supersedes.is_empty() {
                    sup_edges.push((
                        r.meta.id.clone(),
                        r.meta.created.clone(),
                        r.meta.supersedes.clone(),
                    ));
                }
                if wanted.contains(r.meta.id.as_str()) {
                    found.insert(r.meta.id.clone(), r);
                }
            }
        }

        let superseded: HashSet<String> = sup_edges
            .iter()
            .flat_map(|(_, _, sups)| sups.iter().cloned())
            .collect();
        let heads = heads_from_edges(
            sup_edges
                .iter()
                .map(|(id, created, sups)| (id.as_str(), created.as_str(), sups.as_slice())),
        );
        let mut records = Vec::new();
        let mut missing = Vec::new();
        for id in ids {
            match found.remove(id) {
                Some(r) => records.push(r),
                None => missing.push(id.clone()),
            }
        }
        Ok(Recalled {
            records,
            missing,
            superseded,
            heads,
        })
    }

    /// An error when one of the records `ids` holds something this build
    /// does not know: written anew from what was read here, it would lose
    /// that.
    pub fn refuse_rewrite(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            let Some(r) = self.get(id)?.filter(|r| !r.newer.is_empty()) else {
                continue;
            };
            return Err(Error::env(format!(
                "{id} holds what this ktb ({}) does not know: {}. A record written from it here would lose that. Run `ktb update` (or move the mise pin) first",
                crate::VERSION,
                r.unknown()
            )));
        }
        Ok(())
    }

    /// Lightweight loader for `ops::status`: loads `Kind::Intent` records fully
    /// (needed for acceptance checks and progress), while skipping payload
    /// deserialization and cloning for warm non-intent kinds (reading only
    /// active assumption/question ids and supersedes tables).
    pub(crate) fn load_for_status(&self) -> Result<StatusRecords> {
        use std::collections::HashSet;
        let stub = |kind: Kind, id: String, created: String, supersedes: Vec<String>| Record {
            meta: Meta {
                id,
                kind,
                title: String::new(),
                created,
                links: Vec::new(),
                supersedes,
                paths: Vec::new(),
                tags: Vec::new(),
                subject: String::new(),
                source: String::new(),
                tracker: String::new(),
                check: String::new(),
                severity: String::new(),
                confidence: None,
                leash: None,
            },
            body: String::new(),
            path: String::new(),
            newer: Vec::new(),
        };
        let mut records = Vec::new();
        let mut bad = Vec::new();
        let mut assumption_ids = Vec::new();
        let mut question_ids = Vec::new();
        let mut gone: HashSet<String> = HashSet::new();
        let mut any_non_intent = false;

        let stamp_text = crate::stamp_text(&self.root);
        let base = fs::canonicalize(&self.root).ok();
        let ktesio_linked = is_symlink(&self.root.join(KTESIO_DIR));
        let now = SystemTime::now();

        for &k in &Kind::ALL {
            let dir = self.kind_dir(k);
            if linked_out(&dir, base.as_deref()) {
                bad.push((
                    format!("{KTESIO_DIR}/{}", k.dir()),
                    "a link out of the repo".to_string(),
                ));
                continue;
            }
            let folder_linked = ktesio_linked || is_symlink(&dir);

            if k == Kind::Intent {
                let l = self.load_kind(k, &stamp_text, folder_linked)?;
                for r in l.ok.iter() {
                    for s in &r.meta.supersedes {
                        gone.insert(s.clone());
                    }
                    records.push(r.clone());
                }
                bad.extend(l.bad.iter().cloned());
                continue;
            }

            let bypass = self.take_bypass(k);
            let stamp = self.stamp(&dir)?;
            let Some(entries) = stamp else {
                continue;
            };

            // Fast path A: warm in-memory kind cache (no cloning of non-intent records).
            if !bypass && !folder_linked {
                let mem = self
                    .cache
                    .kinds
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&k).cloned());
                if let Some(l) = mem
                    && l.trusted
                    && l.stamp.as_deref() == Some(entries.as_slice())
                    && l.stamp_text == stamp_text
                {
                    if !l.ok.is_empty() {
                        any_non_intent = true;
                    }
                    for r in &l.ok {
                        if !r.meta.supersedes.is_empty() {
                            for s in &r.meta.supersedes {
                                gone.insert(s.clone());
                            }
                            records.push(stub(
                                k,
                                r.meta.id.clone(),
                                r.meta.created.clone(),
                                r.meta.supersedes.clone(),
                            ));
                        }
                        if k == Kind::Assumption {
                            assumption_ids.push(r.meta.id.clone());
                        } else if k == Kind::Question {
                            question_ids.push(r.meta.id.clone());
                        }
                    }
                    bad.extend(l.bad.iter().cloned());
                    continue;
                }
            }

            // Fast path B: warm disk cache matching every entry in the folder.
            // Skips decoding all non-intent record payloads completely.
            if !bypass
                && !folder_linked
                && let Some(dc) = crate::rec_cache::read(&self.root, k, &stamp_text)
                && dc.entries.len() == entries.len()
                && entries.iter().zip(&dc.entries).all(|(e, ce)| {
                    !e.link
                        && e.is_file
                        && !e.racy(now)
                        && ce.matches(e)
                        && !e.racy_for_cache(dc.written_secs, dc.written_nanos)
                })
            {
                if !dc.entries.is_empty() {
                    any_non_intent = true;
                }
                for s in dc.supersedes {
                    for old in &s.supersedes {
                        gone.insert(old.clone());
                    }
                    records.push(stub(k, s.id, s.created, s.supersedes));
                }
                if k == Kind::Assumption {
                    for ce in &dc.entries {
                        if let Some(id) = ce.name.strip_suffix(".md") {
                            assumption_ids.push(id.to_string());
                        }
                    }
                } else if k == Kind::Question {
                    for ce in &dc.entries {
                        if let Some(id) = ce.name.strip_suffix(".md") {
                            question_ids.push(id.to_string());
                        }
                    }
                }
                continue;
            }

            // Fallback: cold/edited/racy kind — full load warms the cache for next time.
            let l = self.load_kind_with_stamp(
                k,
                Some(entries),
                &stamp_text,
                folder_linked,
                bypass,
                now,
            )?;
            if !l.ok.is_empty() {
                any_non_intent = true;
            }
            for r in &l.ok {
                if !r.meta.supersedes.is_empty() {
                    for s in &r.meta.supersedes {
                        gone.insert(s.clone());
                    }
                    records.push(stub(
                        k,
                        r.meta.id.clone(),
                        r.meta.created.clone(),
                        r.meta.supersedes.clone(),
                    ));
                }
                if k == Kind::Assumption {
                    assumption_ids.push(r.meta.id.clone());
                } else if k == Kind::Question {
                    question_ids.push(r.meta.id.clone());
                }
            }
            bad.extend(l.bad.iter().cloned());
        }

        for r in self.foreign(base.as_deref(), &stamp_text) {
            any_non_intent = true;
            if !r.meta.supersedes.is_empty() {
                for s in &r.meta.supersedes {
                    gone.insert(s.clone());
                }
                records.push(stub(
                    r.meta.kind,
                    r.meta.id,
                    r.meta.created,
                    r.meta.supersedes,
                ));
            }
        }
        if records.is_empty() && any_non_intent {
            // Preserve non-empty records signal for `import_source` when only
            // non-intent records exist in the repo.
            records.push(stub(
                Kind::Decision,
                String::new(),
                String::new(),
                Vec::new(),
            ));
        }
        records.sort_unstable_by(|a, b| a.meta.id.cmp(&b.meta.id));

        let open_assumptions = assumption_ids
            .iter()
            .filter(|id| !gone.contains(id.as_str()))
            .count();
        let open_questions = question_ids
            .iter()
            .filter(|id| !gone.contains(id.as_str()))
            .count();
        Ok(StatusRecords {
            records,
            open_assumptions,
            open_questions,
            bad,
        })
    }

    /// All records of the given kinds, sorted by id. Files that fail to
    /// parse or validate are returned separately as `(path, reason)`.
    /// A kind whose folder lists the same files, sizes and modified times
    /// as at the last load is not parsed again. Asked for every kind, it
    /// also gives the records of kinds only a newer `ktb` has.
    pub fn load(&self, kinds: &[Kind]) -> Result<(Vec<Record>, Vec<Invalid>)> {
        let mut ok = Vec::new();
        let mut bad = Vec::new();
        let stamp_text = crate::stamp_text(&self.root);
        let base = fs::canonicalize(&self.root).ok();
        let ktesio_linked = is_symlink(&self.root.join(KTESIO_DIR));
        let mut seen: Vec<Kind> = Vec::new();
        for &k in kinds {
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            let dir = self.kind_dir(k);
            // A kind folder linked out of the repo holds no records of it.
            if linked_out(&dir, base.as_deref()) {
                bad.push((
                    format!("{KTESIO_DIR}/{}", k.dir()),
                    "a link out of the repo".to_string(),
                ));
                continue;
            }
            let folder_linked = ktesio_linked || is_symlink(&dir);
            let l = self.load_kind(k, &stamp_text, folder_linked)?;
            ok.extend(l.ok.iter().cloned());
            bad.extend(l.bad.iter().cloned());
        }
        if Kind::ALL.iter().all(|k| seen.contains(k)) {
            ok.extend(self.foreign(base.as_deref(), &stamp_text));
        }
        ok.sort_unstable_by(|a, b| a.meta.id.cmp(&b.meta.id));
        Ok((ok, bad))
    }

    /// Validate, check referenced ids exist, assign an id and write the file
    /// atomically. Returns the stored record.
    pub fn create(&self, mut meta: Meta, body: &str) -> Result<Record> {
        if meta.created.is_empty() {
            meta.created = crate::util::today();
        }
        let dir = self.kind_dir(meta.kind);
        meta.id = loop {
            let id = new_id(meta.kind.prefix());
            if !dir.join(format!("{id}.md")).exists() {
                break id;
            }
        };
        validate(&meta, body)?;
        let refs = meta
            .links
            .iter()
            .filter_map(|l| l.split_once(':').map(|(_, id)| id))
            .chain(meta.supersedes.iter().map(String::as_str));
        for id in refs {
            if self.get(id)?.is_none() {
                return Err(Error::usage(format!("unknown record {id}")));
            }
        }
        let rel = Self::rel(meta.kind, &meta.id);
        write_in_repo(&self.root, &rel, render(&meta, body).as_bytes())?;
        Ok(Record {
            meta,
            body: body.trim().to_string(),
            path: rel,
            newer: Vec::new(),
        })
    }
}

/// Write `bytes` to `path` through a temp file and a rename, so a reader or
/// a failed write never sees a partial file: it is the old file or the new
/// one. A symlink is followed, so the file it points at is replaced and the
/// link stays. An existing file keeps its permissions, and one that cannot
/// be opened for writing is left alone, as `fs::write` would. On any error
/// the temp file is removed and the error names `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let named =
        |e: std::io::Error| std::io::Error::new(e.kind(), format!("{}: {e}", path.display()));
    let real = follow_links(path);
    let perms = match fs::metadata(&real) {
        Ok(m) => {
            // A rename would replace a file the person made read-only.
            fs::OpenOptions::new()
                .write(true)
                .open(&real)
                .map_err(named)?;
            Some(m.permissions())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(named(e)),
    };
    let Some(name) = real.file_name() else {
        return Err(named(std::io::ErrorKind::InvalidInput.into()));
    };
    static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);
    let mut name = name.to_os_string();
    name.push(format!(
        ".tmp{}.{}",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = real.with_file_name(name);
    let res = (|| {
        let mut o = fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if let Some(p) = &perms {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            o.mode(p.mode() & 0o777);
        }
        let mut f = o.open(&tmp)?;
        // Before any byte goes in, so the temp is never more open than the file.
        if let Some(p) = perms {
            f.set_permissions(p)?;
        }
        #[cfg(all(test, unix))]
        MODE_AT_WRITE.with(|m| {
            use std::os::unix::fs::PermissionsExt;
            m.set(f.metadata().ok().map(|x| x.permissions().mode() & 0o777));
        });
        f.write_all(bytes)?;
        drop(f);
        rename(&tmp, &real)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res.map_err(named)
}

/// The first part of `rel` that is a link out of the repo, or one to
/// nothing: a folder or file made through it would land at its target. A
/// link to somewhere else in the repo is fine, and so is a `root` that is
/// itself reached through one.
pub fn link_out(root: &Path, rel: &str) -> Option<String> {
    let mut at = PathBuf::new();
    for part in Path::new(rel).components() {
        match part {
            std::path::Component::CurDir => continue,
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {
                return Some(rel.replace('\\', "/"));
            }
            std::path::Component::Normal(_) => {}
        }
        at.push(part);
        let p = root.join(&at);
        if !fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        let inside = fs::canonicalize(root)
            .ok()
            .zip(fs::canonicalize(&p).ok())
            .is_some_and(|(r, p)| p.starts_with(r));
        if !inside {
            return Some(at.to_string_lossy().replace('\\', "/"));
        }
    }
    None
}

/// An error naming the link when `rel` leads out of the repo through one: a
/// cloned repo could aim it at any file of the user's.
pub fn stays_in_repo(root: &Path, rel: &str) -> std::io::Result<()> {
    match link_out(root, rel) {
        None => Ok(()),
        Some(l) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "{rel} was not written: {l} is a link that leads out of the repo or to nothing; remove the link"
            ),
        )),
    }
}

/// [`write_atomic`] for a file of the repo, with its folder made when
/// missing: how everything under `.ktesio` is written. Refused, with
/// nothing made, when a link leads out of the repo ([`stays_in_repo`]).
pub fn write_in_repo(root: &Path, rel: &str, bytes: &[u8]) -> std::io::Result<()> {
    stays_in_repo(root, rel)?;
    let p = root.join(rel);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)
            .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", d.display())))?;
    }
    write_atomic(&p, bytes)
}

/// `path` with its symlinks followed to the file they name (a dangling link
/// to the file it would create). A loop stops after 40 links.
fn follow_links(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    for _ in 0..40 {
        let Ok(to) = fs::read_link(&p) else { break };
        p = match p.parent() {
            Some(dir) => dir.join(to),
            None => to,
        };
    }
    p
}

#[cfg(test)]
thread_local! {
    /// Makes the next renames in `write_atomic` fail, on this thread only.
    pub(crate) static FAIL_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(all(test, unix))]
thread_local! {
    /// The temp file's mode just before `write_atomic` writes into it.
    static MODE_AT_WRITE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if FAIL_RENAME.with(|f| f.get()) {
        return Err(std::io::Error::other("rename failed (test)"));
    }
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(kind: Kind) -> Meta {
        Meta {
            id: format!("{}-abc123", kind.prefix()),
            kind,
            title: "Use SQLite for the cache".into(),
            created: "2026-11-26".into(),
            links: vec!["depends_on:int-xyz789".into()],
            supersedes: vec![],
            paths: vec![],
            tags: vec![],
            subject: String::new(),
            source: String::new(),
            tracker: String::new(),
            check: String::new(),
            severity: String::new(),
            confidence: None,
            leash: None,
        }
    }

    #[test]
    fn roundtrip() {
        let m = meta(Kind::Decision);
        let text = render(&m, "Because it is embedded.\n");
        assert!(text.starts_with("+++\nid = \"dec-abc123\"\nkind = \"decision\"\n"));
        let (m2, body) = parse(&text).unwrap();
        assert_eq!(m, m2);
        assert_eq!(body, "Because it is embedded.");
        let (m3, _) = parse(&text.replace('\n', "\r\n")).unwrap();
        assert_eq!(m, m3);
    }

    #[test]
    fn heads_follow_chains_and_skip_cycles() {
        let rec = |id: &str, created: &str, sup: &[&str]| Record {
            meta: Meta {
                id: id.into(),
                created: created.into(),
                supersedes: sup.iter().map(|s| s.to_string()).collect(),
                ..meta(Kind::Intent)
            },
            body: String::new(),
            path: String::new(),
            newer: Vec::new(),
        };
        let h = heads(&[
            rec("int-aaaaa1", "2026-11-01", &[]),
            rec("int-aaaaa2", "2026-11-02", &["int-aaaaa1"]),
            rec("int-aaaaa3", "2026-11-03", &["int-aaaaa2"]),
            // Two records supersede the same one: the newer is followed.
            rec("int-bbbbb1", "2026-11-01", &[]),
            rec("int-bbbbb2", "2026-11-02", &["int-bbbbb1"]),
            rec("int-bbbbb3", "2026-11-05", &["int-bbbbb1"]),
            // A cycle has no live head.
            rec("int-ccccc1", "2026-11-01", &["int-ccccc2"]),
            rec("int-ccccc2", "2026-11-02", &["int-ccccc1"]),
        ]);
        assert_eq!(h["int-aaaaa1"], "int-aaaaa3");
        assert_eq!(h["int-aaaaa2"], "int-aaaaa3");
        assert_eq!(h["int-bbbbb1"], "int-bbbbb3");
        assert!(!h.contains_key("int-aaaaa3"));
        assert!(!h.contains_key("int-ccccc1") && !h.contains_key("int-ccccc2"));
    }

    #[test]
    fn long_titles_are_cut_at_a_word() {
        let short = "Use SQLite";
        assert_eq!(fit_title(short), (short.into(), String::new()));
        // Further lines move whole, with nothing cut.
        assert_eq!(
            fit_title(" Use SQLite \n\nNo server. \n"),
            (short.into(), "No server.".into())
        );
        let long = format!("{} and then some more words", "word ".repeat(23).trim_end());
        let (t, rest) = fit_title(&long);
        assert_eq!(t, format!("{}...", "word ".repeat(23).trim_end()));
        assert_eq!(rest, "...and then some more words");
        assert!(t.len() <= MAX_TITLE);
        // No space to cut at: the last whole character that fits.
        let (t, rest) = fit_title(&"é".repeat(70));
        assert_eq!((t.len(), rest.len()), (58 * 2 + 3, 3 + 12 * 2));
        let mut m = meta(Kind::Decision);
        m.title = t;
        validate(&m, "").unwrap();
        // A file written by hand is told how far over it is.
        m.title = "x".repeat(131);
        let e = validate(&m, "").unwrap_err();
        assert!(e.msg().contains("131 bytes, 11 over"), "{}", e.msg());
    }

    #[test]
    fn rejects_bad_records() {
        assert!(parse("id = 1").is_err());
        assert!(parse("+++\nid = \"x\"\n").is_err());
        assert!(
            parse("+++\nid = \"dec-abc123\"\nkind = \"decision\"\ntitle = \"t\"\nextra = 1\n+++\n")
                .is_err()
        );
        let mut m = meta(Kind::Decision);
        m.links = vec!["calls:int-xyz789".into()];
        assert!(validate(&m, "").is_err());
        let mut m = meta(Kind::Assumption);
        assert!(validate(&m, "").is_err());
        m.confidence = Some(0.7);
        m.leash = Some(2);
        validate(&m, "").unwrap();
        m.kind = Kind::Decision;
        assert!(validate(&m, "").is_err());
    }

    #[test]
    fn ids() {
        assert!(valid_id("dec-abc123"));
        assert!(!valid_id("dec-abc12"));
        assert!(!valid_id("xyz-abc123"));
        assert!(!valid_id("dec-ABC123"));
        assert!(!valid_id("dec-abc12u"));
        assert_eq!(Kind::from_id("asm-000000"), Some(Kind::Assumption));
    }

    /// int-v51f0b#ac1, int-v51f0b#ac4: only a body's own status lines move.
    #[test]
    fn status_lines() {
        let body = "Why.\nStatus: open\r\n**Status:** backlog\n  **Status**: ready-for-dev\nStatuses: x\nThe Status: y\n```\nStatus: in-code\n```\nac1: a";
        let (out, n) = set_status(body, "done");
        assert_eq!(n, 3);
        assert_eq!(
            out,
            "Why.\nStatus: done\r\n**Status:** done\n  **Status**: done\nStatuses: x\nThe Status: y\n```\nStatus: in-code\n```\nac1: a"
        );
        assert_eq!(
            set_status("Why.\nac1: a\n", "done"),
            ("Why.\nac1: a\n".into(), 0)
        );
        assert!(same_but_status("A\nStatus: open\n", "A\nStatus: done\n"));
        assert!(!same_but_status("A\nStatus: open\n", "B\nStatus: open\n"));
        assert!(!same_but_status("A\nStatus: open\n", "A\n"));
        // A `~~~` line inside a backtick fence neither closes nor opens one,
        // and a note after the old value goes with it.
        let (out, n) = set_status(
            "```\n~~~\nStatus: x\n```\nStatus: in-progress (tasks.md 2/3)\n",
            "done",
        );
        assert_eq!(
            (out.as_str(), n),
            ("```\n~~~\nStatus: x\n```\nStatus: done\n", 1)
        );
    }

    /// A temp folder removed when the test ends.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let d = std::env::temp_dir()
                .join(format!("ktesio-model-atomic-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Scratch(d)
        }
        /// Every file name in the folder, sorted.
        fn names(&self) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// int-c0kkth#ac2: when the final rename fails the original file is
    /// intact, no temp file is left and the error names the path.
    #[test]
    fn a_failed_rename_keeps_the_original() {
        let d = Scratch::new("rename");
        let p = d.0.join("AGENTS.md");
        fs::write(&p, "# old\n").unwrap();
        FAIL_RENAME.with(|f| f.set(true));
        let e = write_atomic(&p, b"# new\n").unwrap_err();
        FAIL_RENAME.with(|f| f.set(false));
        assert!(e.to_string().contains(&p.display().to_string()), "{e}");
        assert_eq!(fs::read_to_string(&p).unwrap(), "# old\n");
        assert_eq!(d.names(), ["AGENTS.md"]);
        // A real failure: the target is a folder.
        fs::create_dir(d.0.join("dir")).unwrap();
        let e = write_atomic(&d.0.join("dir"), b"x").unwrap_err();
        assert!(e.to_string().contains("dir"), "{e}");
        assert_eq!(d.names(), ["AGENTS.md", "dir"]);
        write_atomic(&p, b"# new\n").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "# new\n");
        assert_eq!(d.names(), ["AGENTS.md", "dir"]);
    }

    /// int-c0kkth#ac2: a write keeps the file's permissions, the temp file
    /// included before any byte goes in, leaves a file it cannot open for
    /// writing alone, and names a missing folder's path.
    #[cfg(unix)]
    #[test]
    fn a_write_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = Scratch::new("perms");
        let p = d.0.join("run.sh");
        fs::write(&p, "old").unwrap();
        // Not run: only its mode is read.
        fs::set_permissions(&p, fs::Permissions::from_mode(0o751)).unwrap();
        write_atomic(&p, b"new").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o751
        );
        // A 0o600 file of tokens: the temp is 0o600 before any byte goes in.
        let secret = d.0.join(".mcp.json");
        fs::write(&secret, "{}").unwrap();
        fs::set_permissions(&secret, fs::Permissions::from_mode(0o600)).unwrap();
        MODE_AT_WRITE.with(|m| m.set(None));
        FAIL_RENAME.with(|f| f.set(true));
        let e = write_atomic(&secret, b"{\"token\":1}");
        FAIL_RENAME.with(|f| f.set(false));
        assert!(e.is_err());
        assert_eq!(MODE_AT_WRITE.with(|m| m.get()), Some(0o600));
        assert_eq!(fs::read_to_string(&secret).unwrap(), "{}");
        assert_eq!(
            fs::metadata(&secret).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(&secret).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
        // A process that can write anyway (root) cannot show this.
        if fs::OpenOptions::new().write(true).open(&p).is_err() {
            let e = write_atomic(&p, b"newer").unwrap_err();
            assert!(e.to_string().contains("run.sh"), "{e}");
            assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        }
        let gone = d.0.join("no/such.toml");
        let e = write_atomic(&gone, b"x").unwrap_err();
        assert!(e.to_string().contains("no/such.toml"), "{e}");
        assert_eq!(d.names(), ["run.sh"]);
    }

    /// int-c0kkth#ac2: writing through a symlink (CLAUDE.md pointing at
    /// AGENTS.md) replaces the file it names and keeps the link.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_link_keeps_it() {
        let d = Scratch::new("link");
        fs::write(d.0.join("AGENTS.md"), "# old\n").unwrap();
        std::os::unix::fs::symlink("AGENTS.md", d.0.join("CLAUDE.md")).unwrap();
        write_atomic(&d.0.join("CLAUDE.md"), b"# new\n").unwrap();
        let link = fs::symlink_metadata(d.0.join("CLAUDE.md")).unwrap();
        assert!(link.file_type().is_symlink());
        assert_eq!(
            fs::read_to_string(d.0.join("AGENTS.md")).unwrap(),
            "# new\n"
        );
        assert_eq!(d.names(), ["AGENTS.md", "CLAUDE.md"]);
        // A dangling link gets the file it names.
        std::os::unix::fs::symlink("new.md", d.0.join("ghost.md")).unwrap();
        write_atomic(&d.0.join("ghost.md"), b"x").unwrap();
        assert_eq!(fs::read_to_string(d.0.join("new.md")).unwrap(), "x");
        assert!(
            fs::symlink_metadata(d.0.join("ghost.md"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn link_out_rejects_parent_and_absolute_paths() {
        let d = Scratch::new("traversal");
        for bad in ["../outside.md", "a/../../outside.md", "/etc/passwd"] {
            assert!(link_out(&d.0, bad).is_some(), "expected reject for {bad}");
            assert!(stays_in_repo(&d.0, bad).is_err(), "expected err for {bad}");
        }
        assert!(link_out(&d.0, ".ktesio/decisions/dec-aaaaaa.md").is_none());
        assert!(link_out(&d.0, "./.ktesio/decisions/dec-aaaaaa.md").is_none());
    }
}
