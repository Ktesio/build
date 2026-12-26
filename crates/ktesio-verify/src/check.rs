//! Drift between records and code: invalid files, broken links,
//! contradictions, records marked dropped at their source, imported records
//! whose document changed, intents an older import cut short, paths that
//! no longer exist, records whose code changed after they were written,
//! records whose `ref` document changed after them, spent leashes, and
//! records whose supersedes chain forks into more than one live record.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use ktesio_model::{Config, Kind, Record, Repo, Result, git, git_history, path_matches};
use ktesio_store::Store;
use serde::{Deserialize, Serialize};

use crate::st;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckArgs {
    /// `touched` (default): records covering changed files, plus the cheap
    /// whole-repo checks. `all`: every record against git history.
    #[serde(default)]
    pub scope: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Finding {
    pub kind: &'static str,
    /// `error` fails the check; `warn` is for a person to look at.
    pub severity: &'static str,
    pub id: String,
    pub msg: String,
    /// For the digest's tables, not in the JSON: the changed files a
    /// `stale` or `ref-changed` finding is about.
    #[serde(skip)]
    pub files: Vec<String>,
    /// For the digest's tables, not in the JSON: the records `msg` names
    /// with their titles, as (id, title).
    #[serde(skip)]
    pub records: Vec<(String, String)>,
}

impl Finding {
    /// The same finding, naming these records for the digest.
    pub(crate) fn of<'a>(mut self, records: impl IntoIterator<Item = &'a Record>) -> Finding {
        self.records = records
            .into_iter()
            .map(|r| (r.meta.id.clone(), r.meta.title.clone()))
            .collect();
        self
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CheckOut {
    pub ok: bool,
    pub scope: String,
    pub records: usize,
    pub findings: Vec<Finding>,
    /// Why the index, and so what is `gone`, is as last synced: the cache
    /// can't be written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    /// Why the index these were checked against may be behind the tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub ms: u64,
}

pub(crate) fn f(kind: &'static str, severity: &'static str, id: &str, msg: String) -> Finding {
    Finding {
        kind,
        severity,
        id: id.to_string(),
        msg,
        files: Vec::new(),
        records: Vec::new(),
    }
}

/// Active records: those no other record supersedes.
pub(crate) fn active(records: &[Record]) -> Vec<&Record> {
    let gone: BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    records
        .iter()
        .filter(|r| !gone.contains(r.meta.id.as_str()))
        .collect()
}

/// The live records a supersedes chain from `id` ends in, each with the
/// record after `id` it is reached by. A loop ends nowhere.
fn chain_ends<'a>(
    next: &BTreeMap<&'a str, Vec<&'a str>>,
    by_id: &BTreeMap<&'a str, &Record>,
    id: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for &first in next.get(id).into_iter().flatten() {
        let mut stack = vec![first];
        let mut seen = BTreeSet::from([id]);
        while let Some(at) = stack.pop() {
            if !seen.insert(at) {
                continue;
            }
            match next.get(at) {
                Some(n) => stack.extend(n.iter().copied()),
                None if by_id.contains_key(at) && !out.iter().any(|(h, _)| *h == at) => {
                    out.push((at, first));
                }
                None => {}
            }
        }
    }
    out.sort();
    out
}

/// Records two or more records supersede whose chains end in more than
/// one live record that read as versions of one record: of one kind, with
/// the same title or from the same source document. Those are branches
/// that each restated or re-imported it; a split (`record` writes its
/// second part without the source) is left alone. Readers
/// follow a link to it to the newer branch only ([`ktesio_model::heads`]),
/// so the other's text is read nowhere a link names it. One finding per
/// fork names every live record it ends in, the records whose links read
/// through it, and how to settle it. A link to a superseded record whose
/// chain ends in one live record gets none: readers follow it there.
fn forked_chains(records: &[Record]) -> Vec<Finding> {
    let by_id: BTreeMap<&str, &Record> = records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in records {
        for old in r.meta.supersedes.iter().filter(|o| **o != r.meta.id) {
            next.entry(old.as_str())
                .or_default()
                .push(r.meta.id.as_str());
        }
    }
    let followed = ktesio_model::heads(records);
    // Live records by what they link, read once.
    let mut linking: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in records
        .iter()
        .filter(|r| !next.contains_key(r.meta.id.as_str()))
    {
        for target in r
            .meta
            .links
            .iter()
            .filter_map(|l| l.split_once(':').map(|x| x.1))
        {
            let v = linking.entry(target).or_default();
            if !v.contains(&r.meta.id.as_str()) {
                v.push(r.meta.id.as_str());
            }
        }
    }
    // Two records that read as versions of one record.
    let title = |r: &Record| {
        r.meta
            .title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let doc = |r: &Record| {
        let s = r.meta.source.split(['@', '#']).next().unwrap_or("").trim();
        (!s.is_empty()).then(|| s.to_string())
    };
    let alike = |a: &Record, b: &Record| {
        a.meta.kind == b.meta.kind
            && (title(a) == title(b) || doc(a).is_some_and(|d| doc(b) == Some(d)))
    };
    let mut found = Vec::new();
    for (&old, n) in next.iter() {
        let Some(&was) = by_id.get(old) else {
            continue;
        };
        if n.iter().collect::<BTreeSet<_>>().len() < 2 {
            continue;
        }
        let heads = chain_ends(&next, &by_id, old);
        let ends: Vec<&Record> = heads
            .iter()
            .filter_map(|(h, _)| by_id.get(*h).copied())
            .collect();
        let versions = ends
            .iter()
            .enumerate()
            .any(|(i, a)| ends[i + 1..].iter().any(|b| alike(a, b)));
        if heads.len() < 2 || !versions {
            continue;
        }
        // What a link names to reach the fork: the record, or one it
        // superseded on the way.
        let mut before = BTreeSet::from([old]);
        let mut stack = vec![old];
        while let Some(at) = stack.pop() {
            for s in by_id.get(at).map_or(&[][..], |r| &r.meta.supersedes[..]) {
                if before.insert(s.as_str()) {
                    stack.push(s.as_str());
                }
            }
        }
        let mut linked: Vec<&str> = before
            .iter()
            .flat_map(|b| linking.get(b).into_iter().flatten().copied())
            .collect();
        linked.sort();
        linked.dedup();
        let named: Vec<String> = heads
            .iter()
            .map(|(h, by)| {
                if h == by {
                    h.to_string()
                } else {
                    format!("{h} (by {by})")
                }
            })
            .collect();
        let kind = was.meta.kind.as_str();
        // `status` counts a restatement's citations for an intent only.
        let keeps = if was.meta.kind == Kind::Intent {
            "; an intent whose body is one of theirs word for word keeps that one's citations"
        } else {
            ""
        };
        let supersedes: Vec<String> = heads
            .iter()
            .map(|(h, _)| format!("--supersedes {h}"))
            .collect();
        let read = match followed.get(old) {
            Some(h) => format!("; a link to it reads as {h}"),
            None => String::new(),
        };
        let links = if linked.is_empty() {
            String::new()
        } else {
            format!(", as the links of {} do", linked.join(", "))
        };
        found.push(
            f(
                "forked-chain",
                "warn",
                old,
                format!(
                    "{old} is superseded by {} live records: {}{read}{links}. Keep one: write the record that stands for them, its body on stdin, with `ktb record {kind} --title \"…\" {}`{keeps}",
                    heads.len(),
                    named.join(", "),
                    supersedes.join(" ")
                ),
            )
            .of(ends.iter().copied()),
        );
    }
    found
}

/// The `(N more in path)` line an import before 0.0.5 wrote right after
/// the last check it kept: `(checks kept, N, path)`.
fn cut_checks(body: &str) -> Option<(usize, usize, &str)> {
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    lines.windows(2).find_map(|w| {
        let kept: usize = w[0]
            .strip_prefix("ac")?
            .split_once(':')
            .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))?
            .0
            .parse()
            .ok()?;
        let (n, src) = w[1]
            .strip_prefix('(')?
            .strip_suffix(')')?
            .split_once(" more in ")?;
        let src = src.trim();
        (!src.is_empty()).then_some(())?;
        Some((kept, n.parse().ok()?, src))
    })
}

/// Whether `doc` reads now as it did in each commit that added one of the
/// record files `recs` (`added`, from [`added_in`]): `None` when git cannot
/// tell (a record or the document not committed, a git error).
fn doc_unchanged(
    repo: &Repo,
    doc: &str,
    recs: &[&str],
    added: &BTreeMap<String, String>,
) -> Option<bool> {
    let commits: BTreeSet<&str> = recs
        .iter()
        .map(|p| added.get(*p).map(String::as_str))
        .collect::<Option<_>>()?;
    if commits.is_empty() {
        return None;
    }
    for c in commits {
        git(
            &repo.root,
            &["rev-parse", "--verify", "-q", &format!("{c}:./{doc}")],
        )
        .ok()?;
        // `--quiet` exits 1 on a difference; anything else is no answer.
        let diff = ["--literal-pathspecs", "diff", "--quiet", c, "--", doc];
        if ktesio_model::git_find(&repo.root, &diff).ok()?.is_none() {
            return Some(false);
        }
    }
    Some(true)
}

/// Git still lists deleted files below a folder replaced by a symlink.
/// Check each parent before letting repo_file inspect the last component.
fn tracked_file_exists(root: &Path, file: &str) -> bool {
    let mut parts = Path::new(file).components();
    let Some(Component::Normal(name)) = parts.next_back() else {
        return false;
    };
    let mut path = root.to_path_buf();
    for part in parts {
        let Component::Normal(dir) = part else {
            return false;
        };
        path.push(dir);
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            return false;
        }
    }
    path.push(name);
    ktesio_model::repo_file(root, &path).is_ok()
}

/// The names in each folder asked about, read once however many records
/// name a file there.
#[derive(Default)]
struct Names(HashMap<PathBuf, HashSet<String>>);

impl Names {
    /// Whether `p` is on disk under the name it gives. macOS and Windows open
    /// `src/a.rs` when the file is `src/A.rs`; git and Linux do not. Only
    /// another case counts as another name: a folder that can't be listed, and
    /// a name the disk keeps in another Unicode form, are taken as they open.
    fn exists(&mut self, root: &Path, p: &str) -> bool {
        if !root.join(p).exists() {
            return false;
        }
        let mut at = root.to_path_buf();
        for c in Path::new(p).components() {
            if let Component::Normal(n) = c
                && let Some(n) = n.to_str()
            {
                let names = self.0.entry(at.clone()).or_insert_with(|| {
                    std::fs::read_dir(&at)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|e| e.file_name().into_string().ok())
                        .collect()
                });
                let low = n.to_lowercase();
                if !names.contains(n) && names.iter().any(|x| x.to_lowercase() == low) {
                    return false;
                }
            }
            at.push(c);
        }
        true
    }
}

/// (used, leash) for each active assumption.
pub(crate) fn leashes(store: &Store, recs: &[&Record]) -> Result<Vec<(String, i64, i64)>> {
    let mut q = store
        .conn
        .prepare_cached("SELECT count(*) FROM asm_uses WHERE asm=?1")
        .map_err(st)?;
    let mut v = Vec::new();
    for r in recs.iter().filter(|r| r.meta.kind == Kind::Assumption) {
        let used: i64 = q.query_row([&r.meta.id], |x| x.get(0)).map_err(st)?;
        v.push((r.meta.id.clone(), used, r.meta.leash.unwrap_or(1) as i64));
    }
    Ok(v)
}

/// The repo document a `ref` names (`path`, `path@Heading`, `path#anchor`),
/// when it is a Markdown or text file here, not a symlink; a tracker
/// reference such as `#45`, or a code file, is none.
pub(crate) fn ref_doc(repo: &Repo, r: &str) -> Option<String> {
    let p = r.split(['@', '#']).next()?.trim().replace('\\', "/");
    let p = p.strip_prefix("./").unwrap_or(&p);
    let doc = p
        .rsplit_once('.')
        .is_some_and(|(_, e)| ktesio_model::DOC_EXTS.contains(&e.to_ascii_lowercase().as_str()));
    let ok = doc
        && !p.starts_with('/')
        && !p.contains("://")
        && !p.split('/').any(|c| c == "..")
        && std::fs::symlink_metadata(repo.root.join(p)).is_ok_and(|m| m.is_file());
    ok.then(|| p.to_string())
}

/// A Markdown ATX heading (at most 3 spaces in): its level and its text,
/// folded, without a closing run of `#`.
fn heading(l: &str) -> Option<(usize, String)> {
    let t = l.trim_start_matches(' ');
    if l.len() - t.len() > 3 {
        return None;
    }
    let n = t.bytes().take_while(|&b| b == b'#').count();
    let rest = &t[n..];
    if !(1..=6).contains(&n) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let mut text = rest.trim();
    let bare = text.trim_end_matches('#');
    if bare.is_empty() || bare.ends_with([' ', '\t']) {
        text = bare;
    }
    Some((n, fold(text)))
}

fn fold(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The text under the one heading of `doc` that reads `title`, down to the
/// next heading at its level or above. None when no heading or several do.
fn section(doc: &str, title: &str) -> Option<String> {
    let want = fold(title);
    if want.is_empty() {
        return None;
    }
    let lines: Vec<&str> = doc.lines().map(|l| l.trim_end()).collect();
    // The open code fence: its character and length.
    let mut fence: Option<(u8, usize)> = None;
    let heads: Vec<(usize, usize, String)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let t = l.trim_start();
            let c = *t.as_bytes().first()?;
            let run = t.bytes().take_while(|&b| b == c).count();
            if (c == b'`' || c == b'~') && run >= 3 {
                match fence {
                    None => fence = Some((c, run)),
                    Some((f, n)) if f == c && run >= n && t[run..].trim().is_empty() => {
                        fence = None
                    }
                    _ => {}
                }
                return None;
            }
            if fence.is_some() {
                return None;
            }
            heading(l).map(|(n, h)| (i, n, h))
        })
        .collect();
    let mut hits = heads.iter().filter(|h| h.2 == want);
    let (i, n, _) = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    let end = heads
        .iter()
        .find(|h| h.0 > *i && h.1 <= *n)
        .map_or(lines.len(), |h| h.0);
    Some(lines[i + 1..end].join("\n").trim().to_string())
}

/// The records of `by_doc` (document to the records that `ref` it) whose
/// document changed after the commit that added the record: the section
/// the `ref` anchor or the record's title names when the document had
/// exactly one such heading then, else the whole document. A record not
/// committed, or a document not in that commit, is left out.
fn ref_changed<'a>(
    repo: &Repo,
    by_doc: &BTreeMap<String, Vec<&'a Record>>,
) -> Result<Vec<(String, Vec<&'a Record>)>> {
    let paths: Vec<&str> = by_doc.values().flatten().map(|r| r.path.as_str()).collect();
    let added = added_in(repo, &paths)?;
    let mut out = Vec::new();
    for (doc, rs) in by_doc {
        let Ok(now) = std::fs::read_to_string(repo.root.join(doc)) else {
            continue;
        };
        let now = now.replace("\r\n", "\n");
        let mut then: BTreeMap<&str, Option<String>> = BTreeMap::new();
        let mut hit = Vec::new();
        for r in rs {
            let Some(c) = added.get(r.path.as_str()) else {
                continue;
            };
            let Some(old) = then
                .entry(c)
                .or_insert_with(|| {
                    // The document may not be in that commit.
                    git(&repo.root, &["show", &format!("{c}:./{doc}")])
                        .ok()
                        .map(|t| t.replace("\r\n", "\n"))
                })
                .as_deref()
            else {
                continue;
            };
            let anchor = r.meta.tracker.split_once('@').map(|x| x.1);
            let key = anchor.unwrap_or(r.meta.title.as_str());
            let moved = match section(old, key) {
                Some(s) => section(&now, key).as_deref() != Some(s.as_str()),
                // A section it names that was not there: no answer.
                None if anchor.is_some() => false,
                None => old != now,
            };
            if moved {
                hit.push(*r);
            }
        }
        if !hit.is_empty() {
            out.push((doc.clone(), hit));
        }
    }
    Ok(out)
}

/// In a repo with `[[status]]`: status tags that name no status (one
/// finding per word), and built intents still in a status with no flags.
/// `built` gives the built intents, computed once for the whole check.
fn status_findings<'a>(
    statuses: &ktesio_model::Statuses,
    act: &[&Record],
    built: &dyn Fn() -> &'a HashSet<String>,
    out: &mut Vec<Finding>,
) {
    if !statuses.custom {
        return;
    }
    let intents: Vec<&Record> = act
        .iter()
        .copied()
        .filter(|r| r.meta.kind == Kind::Intent)
        .collect();
    let mut words: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for r in &intents {
        // A dropped mark is not among them: it has its own `dropped` finding.
        for w in statuses.undefined(&r.meta.tags) {
            words.entry(w).or_default().push(r);
        }
    }
    let defined = statuses.names().join(", ");
    for (w, rs) in words {
        let ids: Vec<&str> = rs.iter().take(3).map(|r| r.meta.id.as_str()).collect();
        let more = if rs.len() > 3 {
            format!(" and {} more", rs.len() - 3)
        } else {
            String::new()
        };
        // Beside a defined status, `--map-status` leaves the word alone.
        let beside = rs
            .iter()
            .filter(|r| statuses.of_tags(&r.meta.tags).next().is_some())
            .count();
        let fix = match (beside, rs.len() - beside) {
            (0, _) => format!("map it: `ktb record intent --map-status {w}=NEW`"),
            (b, 0) => format!(
                "{b} carry a defined status too: drop the word with `ktb record intent --supersedes ID --state S`"
            ),
            (b, _) => format!(
                "map it: `ktb record intent --map-status {w}=NEW`; {b} carry a defined status too: `--supersedes ID --state S` drops the word"
            ),
        };
        out.push(
            f(
                "status-undefined",
                "warn",
                &rs[0].meta.id,
                format!(
                    "status-{w} on {} intent(s) ({}{more}) names no status ({defined}), so it is not read; {fix}",
                    rs.len(),
                    ids.join(", ")
                ),
            )
            .of(rs.iter().take(3).copied()),
        );
    }
    let idle: Vec<&Record> = intents
        .into_iter()
        .filter(|r| {
            let (done, active, next) = statuses.flags(&r.meta.tags);
            statuses.of_tags(&r.meta.tags).next().is_some() && !done && !active && next
        })
        .collect();
    if idle.is_empty() {
        return;
    }
    let built = built();
    for r in idle.into_iter().filter(|r| built.contains(&r.meta.id)) {
        let s = statuses
            .of_tags(&r.meta.tags)
            .next()
            .map_or("", |s| s.name.as_str());
        out.push(
            f(
                "status-behind",
                "warn",
                &r.meta.id,
                format!(
                    "{} ({}) is built but still status-{s}; move it on: `ktb record intent --supersedes {} --state NEW`",
                    r.meta.id, r.meta.title, r.meta.id
                ),
            )
            .of([r]),
        );
    }
}

pub fn check(repo: &Repo, cfg: &Config, store: &mut Store, a: CheckArgs) -> Result<CheckOut> {
    let t0 = Instant::now();
    let all = a.scope == "all";
    // Run `git status` once, then reuse its clean entries so sync avoids a
    // redundant full-tree `lstat` pass on top of status.
    let ch = crate::changes(repo)?;
    let said = ktesio_index::sync_to_read_with_dirty(
        repo,
        cfg,
        store,
        &mut ktesio_index::Models::default(),
        ch.git.then_some(&ch.dirty),
    )?;
    let (records, bad) = repo.load(&Kind::ALL)?;
    let mut out = CheckOut {
        scope: if all { "all".into() } else { "touched".into() },
        records: records.len(),
        stale: said.stale,
        warning: said.warning,
        ..Default::default()
    };
    for (path, why) in &bad {
        out.findings
            .push(f("invalid", "error", path, format!("{path}: {why}")));
    }
    let part: Vec<&Record> = records.iter().filter(|r| !r.newer.is_empty()).collect();
    if let (Some(first), Some(v)) = (part.first(), ktesio_model::stamp_newer(&repo.root)) {
        let say: Vec<String> = part
            .iter()
            .take(5)
            .map(|r| format!("{} ({})", r.meta.id, r.unknown()))
            .collect();
        let more = match part.len() {
            0..=5 => String::new(),
            n => format!(" and {} more", n - 5),
        };
        out.findings.push(
            f(
                "newer-ktb",
                "warn",
                &first.meta.id,
                format!(
                    "{} record(s) hold what this ktb ({}) does not know: {}{more}. ktb {v} last set this repo up and may have written it: run `ktb update` (or move the mise pin). The rest of each is read, and this ktb does not restate them",
                    part.len(),
                    ktesio_model::VERSION,
                    say.join(", "),
                ),
            )
            .of(part.iter().take(3).copied()),
        );
    }
    let ids: BTreeSet<&str> = records.iter().map(|r| r.meta.id.as_str()).collect();
    let shared = ktesio_model::load_shared(&repo.root, cfg);
    for issue in &shared.issues {
        out.findings
            .push(f(issue.kind, "warn", &issue.path, issue.msg.clone()));
    }
    let shared_ids: HashSet<&str> = shared
        .records
        .iter()
        .map(|sr| sr.record.meta.id.as_str())
        .collect();
    for r in &records {
        let refs = r
            .meta
            .links
            .iter()
            .filter_map(|l| l.split_once(':').map(|x| x.1))
            .chain(r.meta.supersedes.iter().map(String::as_str));
        for id in refs {
            // A record of a newer ktb's kind may be where this one does not
            // look, or not read here: the warning above names the link.
            if !ids.contains(id) && !shared_ids.contains(id) && !ktesio_model::foreign_id(id) {
                out.findings.push(f(
                    "broken-link",
                    "error",
                    &r.meta.id,
                    format!("{} links to {id}, which does not exist", r.meta.id),
                ));
            }
        }
    }
    let act = active(&records);
    let mut subjects: BTreeMap<String, Vec<&ktesio_model::Record>> = BTreeMap::new();
    for r in act.iter().filter(|r| {
        matches!(r.meta.kind, Kind::Decision | Kind::Contract) && !r.meta.subject.is_empty()
    }) {
        subjects
            .entry(r.meta.subject.to_ascii_lowercase())
            .or_default()
            .push(r);
    }
    // A decision that `depends_on` another on its subject extends it: only
    // the ones nothing on the subject builds on can contradict each other.
    let subjects: BTreeMap<String, Vec<&str>> = subjects
        .into_iter()
        .map(|(s, rs)| {
            let heads = rs
                .iter()
                .filter(|r| {
                    !rs.iter().any(|o| {
                        o.meta
                            .links
                            .iter()
                            .any(|l| l.strip_prefix("depends_on:") == Some(r.meta.id.as_str()))
                    })
                })
                .map(|r| r.meta.id.as_str())
                .collect();
            (s, heads)
        })
        .collect();
    for (s, v) in subjects.iter().filter(|(_, v)| v.len() > 1) {
        out.findings.push(f(
            "contradiction",
            "error",
            v[0],
            format!(
                "{} all settle {s:?}; supersede the older ones",
                v.join(", ")
            ),
        ));
    }
    // Cross-repo contradiction check against read-only `[memory] shared` decisions/contracts.
    if !shared.records.is_empty() {
        for r in act.iter().filter(|r| {
            matches!(r.meta.kind, Kind::Decision | Kind::Contract) && !r.meta.subject.is_empty()
        }) {
            let subj = r.meta.subject.to_ascii_lowercase();
            for sr in
                shared.records.iter().filter(|sr| {
                    matches!(sr.record.meta.kind, Kind::Decision | Kind::Contract)
                        && sr.record.meta.subject.eq_ignore_ascii_case(&subj)
                        && sr.record.meta.id != r.meta.id
                        && !r.meta.supersedes.contains(&sr.record.meta.id)
                        && !r.meta.links.iter().any(|l| {
                            l.strip_prefix("depends_on:") == Some(sr.record.meta.id.as_str())
                        })
                })
            {
                out.findings.push(f(
                    "contradiction",
                    "warn",
                    &r.meta.id,
                    format!(
                        "{} and {} ({}) both settle {:?}; supersede or link with depends_on",
                        r.meta.id, sr.record.meta.id, sr.provenance, subj
                    ),
                ));
            }
        }
    }
    out.findings.extend(forked_chains(&records));
    // Marked superseded, rejected or dropped where it came from, yet active
    // here: nothing replaced it on import, so a person has to. An intent
    // that is done is closed already, as `status` counts it.
    // Read as progress reads them: from ktesio.toml at the root.
    let statuses = ktesio_model::Statuses::load(&repo.root);
    let graph: OnceCell<(HashSet<String>, HashSet<String>)> = OnceCell::new();
    let flags = || graph.get_or_init(|| ktesio_model::done_and_built(&repo.root, &records));
    status_findings(&statuses, &act, &|| &flags().1, &mut out.findings);
    let is_done = |r: &Record| {
        r.meta.kind == Kind::Intent
            && (statuses.flags(&r.meta.tags).0 || flags().0.contains(&r.meta.id))
    };
    for r in act
        .iter()
        .filter(|r| !r.meta.tags.iter().any(|t| t == "history"))
    {
        let marked = r
            .meta
            .tags
            .iter()
            .filter_map(|t| t.strip_prefix("status-"))
            .any(ktesio_model::status_dropped)
            || r.meta.kind == Kind::Intent && ktesio_model::title_given_up(&r.meta.title).is_some();
        if !marked || is_done(r) {
            continue;
        }
        if let Some(w) = r
            .meta
            .tags
            .iter()
            .filter_map(|t| t.strip_prefix("status-"))
            .find(|w| ktesio_model::status_dropped(w))
        {
            out.findings.push(
                f(
                    "dropped",
                    "warn",
                    &r.meta.id,
                    format!(
                        "{} ({}) is marked {w} at its source but is still active; supersede it with what replaced it, or run `ktb import` again",
                        r.meta.id, r.meta.title
                    ),
                )
                .of([*r]),
            );
        } else if r.meta.kind == Kind::Intent
            && let Some(m) = ktesio_model::title_given_up(&r.meta.title)
        {
            // A hand-written intent says it in its title, as an epics
            // heading does on import.
            out.findings.push(
                f(
                    "dropped",
                    "warn",
                    &r.meta.id,
                    format!(
                        "{} ({}) is marked {m} in its title but is still active; supersede it with what replaced it, or with a history decision",
                        r.meta.id, r.meta.title
                    ),
                )
                .of([*r]),
            );
        }
    }
    // Imports before 0.0.5 kept 20 checks and pointed at the document for
    // the rest; a re-import keeps every check, as part intents if need be.
    // Only for a live record imported from that document: a dropped one has
    // the `dropped` finding, and import cannot match a hand-written one.
    for r in act.iter().filter(|r| {
        r.meta.kind == Kind::Intent
            && !r.meta.tags.iter().any(|t| {
                t == "history"
                    || t.strip_prefix("status-")
                        .is_some_and(ktesio_model::status_dropped)
            })
    }) {
        let path = r.meta.source.split(['@', '#']).next().unwrap_or("");
        let Some((kept, n, src)) = cut_checks(&r.body).filter(|c| !path.is_empty() && c.2 == path)
        else {
            continue;
        };
        let from = ["bmad", "speckit"]
            .into_iter()
            .find(|k| r.meta.tags.iter().any(|t| t == k))
            .map_or(String::new(), |k| format!(" --from {k}"));
        out.findings.push(
            f(
                "cut-checks",
                "warn",
                &r.meta.id,
                format!(
                    "{} ({}) holds only its first {kept} checks; {n} more are in {src}. `ktb import{from}` of that document restores every check (`--dry-run` first to see what changes)",
                    r.meta.id, r.meta.title
                ),
            )
            .of([*r]),
        );
    }
    // Imported, then the document was edited: the record holds the old
    // text until the next import supersedes it.
    let drift = ktesio_model::source_drift(repo, &records);
    // Git tells an edit to a document from a new reading of it, from the
    // commits that added the records: one `git log` for them all. In a
    // shallow clone every file looks added by the boundary commit: no answer.
    let rec_files = |ids: &[String]| -> Vec<&str> {
        ids.iter()
            .filter_map(|id| records.iter().find(|r| &r.meta.id == id))
            .map(|r| r.path.as_str())
            .collect()
    };
    let is_shallow = |root: &Path| -> Result<bool> {
        if let Some(dirs) = ktesio_model::git_dirs(root) {
            return Ok(dirs.common_dir.join("shallow").is_file());
        }
        Ok(git(root, &["rev-parse", "--is-shallow-repository"])?.trim() != "false")
    };
    let added = if drift.is_empty() || !ktesio_model::in_git(&repo.root) || is_shallow(&repo.root)?
    {
        BTreeMap::new()
    } else {
        let all: Vec<&str> = drift.iter().flat_map(|d| rec_files(&d.ids)).collect();
        added_in(repo, &all)?
    };
    for d in drift {
        let Some(first) = d.ids.first() else {
            continue;
        };
        let (which, verb, it) = match d.ids.len() {
            1 => {
                let title = act
                    .iter()
                    .find(|r| &r.meta.id == first)
                    .map(|r| r.meta.title.as_str())
                    .unwrap_or("");
                (format!("{first} ({title})"), "matches", "it")
            }
            n if n <= 3 => (d.ids.join(", "), "match", "them"),
            n => (
                format!("{} and {} more", d.ids[..3].join(", "), n - 3),
                "match",
                "them",
            ),
        };
        let was = if d.ids.len() == 1 { "was" } else { "were" };
        let why = match doc_unchanged(repo, &d.path, &rec_files(&d.ids), &added) {
            Some(true) => format!(
                ", though that document is unchanged since {it} {was} imported: ktb {} reads it differently",
                env!("CARGO_PKG_VERSION")
            ),
            Some(false) => format!(", and that document changed since {it} {was} imported"),
            None => String::new(),
        };
        out.findings.push(
            f(
                "source-changed",
                "warn",
                first,
                format!(
                    "{which} no longer {verb} {}, the document {it} came from{why}; `ktb import --from {}` supersedes {it} (`--dry-run` first to see what changes)",
                    d.path,
                    d.from.join("` or `--from "),
                ),
            )
            .of(act
                .iter()
                .filter(|r| d.ids.len() == 1 && &r.meta.id == first)
                .copied()),
        );
    }
    for (id, used, leash) in leashes(store, &act)? {
        if used >= leash {
            let title = act
                .iter()
                .find(|r| r.meta.id == id)
                .map(|r| r.meta.title.as_str())
                .unwrap_or("");
            out.findings.push(f(
                "leash",
                "warn",
                &id,
                format!("assumption {id} ({title}) has used its leash ({used}/{leash}); accept or reject it"),
            ));
        }
    }

    // Paths: gone and stale. Structured docs/configs (`markdown`, `yaml`,
    // `toml`) still check tracked-file presence via git so untracked docs or
    // symlinked folders never mask a missing glob target (int-a5z24j#ac1).
    let indexed: Vec<String> = {
        let mut q = store
            .conn
            .prepare_cached("SELECT path FROM files WHERE lang NOT IN ('markdown', 'yaml', 'toml')")
            .map_err(st)?;
        q.query_map([], |r| r.get(0))
            .map_err(st)?
            .collect::<std::result::Result<_, _>>()
            .map_err(st)?
    };
    let changed = ch.files;
    let with_paths: Vec<&&Record> = act
        .iter()
        .filter(|r| !r.meta.paths.is_empty() && r.meta.kind != Kind::Question)
        .collect();
    // Last change day per file since the oldest record, in one git call.
    let last: BTreeMap<String, String> = if all {
        let oldest = with_paths
            .iter()
            .map(|r| r.meta.created.as_str())
            .filter(|c| !c.is_empty())
            .min()
            .unwrap_or("");
        let mut m = BTreeMap::new();
        if !oldest.is_empty() {
            for (day, p) in changed_since(repo, oldest)? {
                m.entry(p).or_insert(day);
            }
        }
        m
    } else {
        BTreeMap::new()
    };
    let mut adds = Adds::default();
    let mut names = Names::default();
    let mut tracked = None;
    for r in with_paths {
        let covers_changed: Vec<&String> = changed
            .iter()
            .filter(|c| r.meta.paths.iter().any(|p| path_matches(p, c)))
            .collect();
        if !all && covers_changed.is_empty() {
            continue;
        }
        for p in &r.meta.paths {
            if indexed
                .iter()
                .any(|x| path_matches(p, x) && tracked_file_exists(&repo.root, x))
            {
                continue;
            }
            let live = if !p.contains('*') {
                names.exists(&repo.root, p)
            } else if ch.git {
                // The code index skips docs and assets. Git still lists
                // unstaged deletions, so check matching names on disk.
                let files = match &tracked {
                    Some(files) => files,
                    None => tracked.insert(git(&repo.root, &["ls-files", "-z"])?),
                };
                files.split_terminator('\0').any(|file| {
                    path_matches(p, file)
                        && tracked_file_exists(&repo.root, file)
                        && names.exists(&repo.root, file)
                })
            } else {
                false
            };
            if !live {
                out.findings.push(f(
                    "gone",
                    "warn",
                    &r.meta.id,
                    format!("{} names {p}, which matches no file", r.meta.id),
                ));
            }
        }
        if !matches!(
            r.meta.kind,
            Kind::Decision | Kind::Contract | Kind::Control | Kind::Assumption
        ) {
            continue;
        }
        // A record written or changed alongside the code is current by definition.
        let fresh = changed.contains(&r.path);
        let mut hit: Vec<String> = if fresh {
            Vec::new()
        } else {
            covers_changed.iter().map(|s| s.to_string()).collect()
        };
        if all {
            hit.extend(
                last.iter()
                    .filter(|(p, d)| {
                        d.as_str() > r.meta.created.as_str()
                            && r.meta.paths.iter().any(|x| path_matches(x, p))
                    })
                    .map(|(p, _)| p.clone()),
            );
        }
        hit.sort();
        hit.dedup();
        drop_new_records(repo, r, &mut hit, &mut adds)?;
        // Confirmed still true for these files as they are now.
        crate::confirm::drop_confirmed(repo, &r.meta.id, &mut hit);
        if !hit.is_empty() {
            let shown: Vec<&str> = hit.iter().take(3).map(String::as_str).collect();
            let more = if hit.len() > 3 {
                format!(" and {} more", hit.len() - 3)
            } else {
                String::new()
            };
            let mut stale = f(
                "stale",
                "warn",
                &r.meta.id,
                format!(
                    "{} ({}) covers changed code: {}{more}; is it still true? If so: `ktb check --confirm {}`",
                    r.meta.id,
                    r.meta.title,
                    shown.join(", "),
                    r.meta.id
                ),
            )
            .of([*r]);
            stale.files = hit;
            out.findings.push(stale);
        }
    }
    // Written by hand from a document named in `ref`: the document, or
    // the section the record names, changed after the commit that added
    // the record. By default only for documents changed since `HEAD`.
    let mut by_doc: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
    for r in act.iter().filter(|r| {
        r.meta.source.is_empty()
            && r.meta.kind != Kind::Question
            && !r.meta.tags.iter().any(|t| t == "history")
            && !changed.contains(&r.path)
    }) {
        if let Some(doc) = ref_doc(repo, &r.meta.tracker)
            && (all || changed.contains(&doc))
            && !is_done(r)
        {
            by_doc.entry(doc).or_default().push(*r);
        }
    }
    for (doc, rs) in ref_changed(repo, &by_doc)? {
        let (which, words) = match rs.as_slice() {
            [r] => (
                format!("{} ({})", r.meta.id, r.meta.title),
                ["restates", "its", "it", "was", "is it"],
            ),
            _ => {
                let ids: Vec<&str> = rs.iter().map(|r| r.meta.id.as_str()).collect();
                let which = if ids.len() <= 3 {
                    ids.join(", ")
                } else {
                    format!("{} and {} more", ids[..3].join(", "), ids.len() - 3)
                };
                (which, ["restate", "their", "they", "were", "are they"])
            }
        };
        let mut moved = f(
            "ref-changed",
            "warn",
            &rs[0].meta.id,
            format!(
                "{which} {} {doc} ({} `ref`), which changed after {} {} committed; {} still true?",
                words[0], words[1], words[2], words[3], words[4]
            ),
        )
        .of(rs.iter().copied());
        moved.files = vec![doc];
        out.findings.push(moved);
    }
    out.findings.extend(crate::citations::stale_citations(
        repo, cfg, &records, &changed, all,
    )?);
    out.ok = !out.findings.iter().any(|x| x.severity == "error");
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

/// A record's own file: `.ktesio/<kind folder>/<prefix>-<id>.md`.
fn is_record_file(p: &str) -> bool {
    p.strip_prefix(".ktesio/")
        .and_then(|p| p.split_once('/'))
        .is_some_and(|(dir, name)| {
            Kind::ALL.iter().any(|k| {
                k.dir() == dir
                    && name
                        .strip_prefix(k.prefix())
                        .and_then(|n| n.strip_prefix('-'))
                        .and_then(|n| n.strip_suffix(".md"))
                        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
            })
        })
}

/// What [`drop_new_records`] reads from git, once per `check`: each
/// record file's newest adding commit, and for each adding commit of a
/// covering record, the commits on `HEAD` that it does not reach.
#[derive(Default)]
pub(crate) struct Adds {
    added: Option<BTreeMap<String, String>>,
    since: BTreeMap<String, BTreeSet<String>>,
}

/// Drop from `hit`, the changed files under `r`, the record files that are
/// new since `r`: not committed, or added in the commit that added `r` or
/// in one that commit does not reach (a later one, or one merged from a
/// branch since), `r`'s own file included. Such a record is no change to
/// what a record over its folder says, whatever is done to it after; an
/// edit or a deletion of a record that `r`'s commit already had still
/// counts. When `r` is not committed, nothing is dropped.
pub(crate) fn drop_new_records(
    repo: &Repo,
    r: &Record,
    hit: &mut Vec<String>,
    adds: &mut Adds,
) -> Result<()> {
    if !hit.iter().any(|p| is_record_file(p)) {
        return Ok(());
    }
    if adds.added.is_none() {
        let mut m = BTreeMap::new();
        let log = git_history(
            &repo.root,
            &[
                "log",
                "--topo-order",
                "--no-renames",
                "--diff-filter=A",
                "--format=\x01%H",
                "-z",
                "--name-only",
                "--",
                ".ktesio/",
            ],
        )?;
        let mut at = String::new();
        for t in log.split('\0') {
            let t = t.trim_start_matches('\n');
            if let Some(c) = t.strip_prefix('\x01') {
                at = c.to_string();
            } else if is_record_file(t) && !at.is_empty() {
                m.entry(t.to_string()).or_insert_with(|| at.clone());
            }
        }
        adds.added = Some(m);
    }
    let added = adds.added.as_ref().expect("read above");
    let Some(mine) = added.get(&r.path) else {
        return Ok(());
    };
    if !adds.since.contains_key(mine) {
        let out = git(&repo.root, &["rev-list", &format!("{mine}..HEAD")])?;
        let after = out.lines().map(str::to_string).collect();
        adds.since.insert(mine.clone(), after);
    }
    let after = &adds.since[mine];
    hit.retain(|p| {
        !is_record_file(p)
            || added
                .get(p)
                .is_some_and(|c| c != mine && !after.contains(c))
    });
    Ok(())
}

/// The files commits changed since `day`, each with its commit's UTC day,
/// newest first. With `-z`: without it git quotes a name like `café.rs`,
/// and no record's path matches that.
pub(crate) fn changed_since(repo: &Repo, day: &str) -> Result<Vec<(String, String)>> {
    let since = format!("--since={day}T00:00:00Z");
    let log = git_history(
        &repo.root,
        &[
            "log",
            &since,
            "--no-show-signature",
            "-z",
            "--name-only",
            "--format=%x00%ct",
        ],
    )?;
    let mut at = String::new();
    let mut out = Vec::new();
    // An empty NUL-delimited field cannot be a filename. Git inserts a
    // newline before the first path only. Other newlines belong to paths.
    let mut fields = log.split_terminator('\0');
    let mut first = false;
    while let Some(field) = fields.next() {
        if field.is_empty() {
            // %cs follows the committer's offset. Record creation uses UTC.
            at = fields
                .next()
                .and_then(|d| d.parse().ok())
                .map(ktesio_model::date)
                .unwrap_or_default();
            first = true;
        } else {
            let path = if first {
                field.strip_prefix('\n').unwrap_or(field)
            } else {
                field
            };
            out.push((at.clone(), path.to_string()));
            first = false;
        }
    }
    Ok(out)
}

/// The commit that added each of the record files `paths`, relative to the
/// repo, in git calls that fit a command line; a file not committed is
/// missing.
fn added_in(repo: &Repo, paths: &[&str]) -> Result<BTreeMap<String, String>> {
    let mut m = BTreeMap::new();
    for chunk in paths.chunks(200) {
        let mut args = vec![
            "log",
            "--relative",
            "--diff-filter=A",
            "--format=\x01%H",
            "--name-only",
            "--",
        ];
        args.extend(chunk);
        let mut at = String::new();
        for l in git_history(&repo.root, &args)?.lines() {
            if let Some(c) = l.strip_prefix('\x01') {
                at = c.to_string();
            } else if !l.is_empty() && !at.is_empty() {
                m.entry(l.to_string()).or_insert_with(|| at.clone());
            }
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-t3qgk5#ac14: a folder is listed once, whatever number of records
    /// name a file there.
    #[test]
    fn a_folder_is_listed_once() {
        let d = Dir(std::env::temp_dir().join(format!("ktesio-names-{}", std::process::id())));
        let sub = d.0.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("a"), "").unwrap();
        let mut names = Names::default();
        assert!(names.exists(&d.0, "sub/a"));
        std::fs::write(sub.join("b"), "").unwrap();
        assert!(names.exists(&d.0, "sub/b"));
        assert!(!names.exists(&d.0, "sub/c"));
        assert_eq!(names.0.len(), 2, "the repo and sub");
        assert_eq!(names.0[&sub].len(), 1, "not listed again for b");
    }
}
