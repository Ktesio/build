//! `ktb check --confirm <id>`: a person read a `stale` record and the
//! change under it and found it still true. The answer is kept in
//! `.ktesio/confirmed/<id>.toml`, committed with the repo: each changed file
//! under the record with its git blob id then. `check` leaves out a file
//! whose content is still that blob, so the warning comes back only when
//! the file changes again. The record itself is never edited.

use std::collections::BTreeMap;

use ktesio_model::{Error, GitError, Kind, Repo, Result, git, path_matches};
use serde::{Deserialize, Serialize};

use crate::changed_files;
use crate::check::active;

/// Where the confirmations live, relative to the repo.
pub const DIR: &str = ".ktesio/confirmed";

#[derive(Debug, Default, Deserialize, Serialize)]
struct Stamp {
    id: String,
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    /// File to its git blob id when confirmed; empty when it was deleted.
    #[serde(default)]
    files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ConfirmOut {
    pub id: String,
    /// The confirmation file, relative to the repo.
    pub path: String,
    /// The changed files the record was confirmed for.
    pub files: Vec<String>,
}

/// The git blob id of each file as it is now, empty for a missing one.
fn blobs(repo: &Repo, files: &[&str]) -> std::result::Result<BTreeMap<String, String>, GitError> {
    let here: Vec<&str> = files
        .iter()
        .copied()
        .filter(|f| repo.root.join(f).is_file())
        .collect();
    let mut m: BTreeMap<String, String> = files
        .iter()
        .map(|f| (f.to_string(), String::new()))
        .collect();
    if here.is_empty() {
        return Ok(m);
    }
    let mut args = vec!["hash-object", "--"];
    args.extend(&here);
    let out = git(&repo.root, &args)?;
    // One id a line, in order; git fails as a whole on a file it can't read.
    for (f, id) in here.iter().zip(out.lines()) {
        m.insert(f.to_string(), id.to_string());
    }
    Ok(m)
}

// Atomic writes follow links. A stamp must never alias another decision's
// file, even when both targets are inside the repository.
fn stamp_path(repo: &Repo, id: &str) -> Result<String> {
    let rel = format!("{DIR}/{id}.toml");
    ktesio_model::stays_in_repo(&repo.root, &rel)?;
    for (name, dir) in [(DIR, true), (rel.as_str(), false)] {
        match std::fs::symlink_metadata(repo.root.join(name)) {
            Ok(m) if (dir && m.is_dir()) || (!dir && m.is_file()) => {}
            Ok(_) => return Err(Error::usage(format!("invalid confirmation path {name}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(rel)
}

fn read(repo: &Repo, id: &str) -> Option<Stamp> {
    let rel = stamp_path(repo, id).ok()?;
    let t = std::fs::read_to_string(repo.root.join(rel)).ok()?;
    toml::from_str::<Stamp>(&t).ok().filter(|s| s.id == id)
}

/// Drop from `hit`, the changed files under the record `id`, the ones a
/// confirmation holds as they are now.
pub(crate) fn drop_confirmed(repo: &Repo, id: &str, hit: &mut Vec<String>) {
    // A confirmation is not code: it never makes a record stale.
    hit.retain(|f| !f.starts_with(&format!("{DIR}/")));
    if hit.is_empty() {
        return;
    }
    let Some(s) = read(repo, id) else {
        return;
    };
    let known: Vec<&str> = hit
        .iter()
        .map(String::as_str)
        .filter(|f| s.files.contains_key(*f))
        .collect();
    if known.is_empty() {
        return;
    }
    // Best effort: without the ids the warning stays.
    let Ok(now) = blobs(repo, &known) else {
        return;
    };
    hit.retain(|f| match (s.files.get(f), now.get(f)) {
        (Some(was), Some(is)) => was != is,
        _ => true,
    });
}

/// Confirm that the record `id` still holds for every file under it that
/// changed after it was written, as `check --all` finds them.
pub fn confirm(repo: &Repo, id: &str, note: &str) -> Result<ConfirmOut> {
    let (records, _) = repo.load(&Kind::ALL)?;
    let act = active(&records);
    let r = act
        .iter()
        .find(|r| r.meta.id == id)
        .ok_or_else(|| Error::usage(format!("no active record {id}")))?;
    if !matches!(
        r.meta.kind,
        Kind::Decision | Kind::Contract | Kind::Control | Kind::Assumption
    ) || r.meta.paths.is_empty()
    {
        return Err(Error::usage(format!(
            "{id} is not a decision, contract, control or assumption with paths; only those get `stale`"
        )));
    }
    let under = |p: &str| {
        !p.starts_with(&format!("{DIR}/")) && r.meta.paths.iter().any(|x| path_matches(x, p))
    };
    // As `check` finds them: working-tree changes, unless the record
    // changes with them, and files committed after its day.
    let changed = changed_files(repo)?;
    let mut files: Vec<String> = if changed.contains(&r.path) {
        Vec::new()
    } else {
        changed.into_iter().filter(|p| under(p)).collect()
    };
    if !r.meta.created.is_empty() {
        for (day, p) in crate::check::changed_since(repo, &r.meta.created)? {
            if day > r.meta.created && under(&p) {
                files.push(p);
            }
        }
    }
    files.sort();
    files.dedup();
    // New records are no change to it, as `check` reads them.
    crate::check::drop_new_records(repo, r, &mut files, &mut Default::default())?;
    if files.is_empty() {
        return Err(Error::usage(format!(
            "nothing under {id} changed after it was written; there is no `stale` to confirm"
        )));
    }
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    let stamp = Stamp {
        id: id.to_string(),
        date: ktesio_model::today(),
        note: note.trim().to_string(),
        files: blobs(repo, &refs)?,
    };
    save(repo, &stamp, files)
}

fn save(repo: &Repo, stamp: &Stamp, files: Vec<String>) -> Result<ConfirmOut> {
    let id = &stamp.id;
    let rel = stamp_path(repo, id)?;
    let text = toml::to_string(stamp).map_err(|e| Error::usage(e.to_string()))?;
    let text =
        format!("# `ktb check --confirm {id}`: still true for these files as they are.\n{text}");
    ktesio_model::write_in_repo(&repo.root, &rel, text.as_bytes())?;
    Ok(ConfirmOut {
        id: id.to_string(),
        path: rel,
        files,
    })
}

/// Stale decisions with exactly the same complete list of changed files.
#[derive(Debug, Serialize)]
pub struct ReviewGroup {
    pub digest: String,
    pub files: BTreeMap<String, String>,
    pub decisions: Vec<DecisionTitle>,
    #[serde(skip)]
    previous: BTreeMap<String, Stamp>,
}

#[derive(Debug, Serialize)]
pub struct DecisionTitle {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct DecisionReview {
    #[serde(flatten)]
    pub check: crate::CheckOut,
    pub groups: Vec<ReviewGroup>,
}

// In particular, never turn an unreadable path into a confirmed deletion.
// The raw hashes bind the review even when Git clean filters normalize edits.
fn raw_blobs(repo: &Repo, paths: &[&str]) -> Result<BTreeMap<String, String>> {
    let mut args = vec!["hash-object", "--no-filters", "--"];
    let mut result = BTreeMap::new();
    for &path in paths {
        ktesio_model::stays_in_repo(&repo.root, path)?;
        match std::fs::symlink_metadata(repo.root.join(path)) {
            Ok(meta) if meta.is_file() => args.push(path),
            Ok(_) => {
                return Err(Error::usage(format!(
                    "cannot review non-regular file {path}"
                )));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                result.insert(path.to_owned(), String::new());
            }
            Err(e) => return Err(e.into()),
        }
    }
    if args.len() > 3 {
        let out = git(&repo.root, &args)?;
        if out.lines().count() != args.len() - 3 {
            return Err(Error::env("incomplete review hashes"));
        }
        for (path, id) in args[3..].iter().zip(out.lines()) {
            result.insert(path.to_string(), id.to_owned());
        }
    }
    Ok(result)
}

/// Rebuild the review from a full check for both display and confirmation.
/// A touched-only view could omit another changed path in the history.
pub fn review_decisions(
    repo: &Repo,
    cfg: &ktesio_model::Config,
    store: &mut ktesio_store::Store,
) -> Result<DecisionReview> {
    let mut check = crate::check(
        repo,
        cfg,
        store,
        crate::CheckArgs {
            scope: "all".into(),
        },
    )?;
    let (records, _) = repo.load(&Kind::ALL)?;
    let decisions: BTreeMap<_, _> = active(&records)
        .into_iter()
        .filter(|r| r.meta.kind == Kind::Decision)
        .map(|r| (r.meta.id.as_str(), r))
        .collect();
    let mut by_files: BTreeMap<_, Vec<_>> = BTreeMap::new();
    check.findings.retain(|f| {
        if f.kind == "stale"
            && let Some(r) = decisions.get(f.id.as_str())
        {
            by_files.entry(f.files.clone()).or_default().push(*r);
            return false;
        }
        true
    });
    let mut groups = Vec::new();
    for (paths, mut members) in by_files {
        members.sort_by_key(|r| &r.meta.id);
        let mut decisions = Vec::new();
        let mut previous = BTreeMap::new();
        let mut inputs: Vec<&str> = paths.iter().map(String::as_str).collect();
        for r in members {
            let id = &r.meta.id;
            inputs.push(&r.path);
            decisions.push(DecisionTitle {
                id: id.clone(),
                title: r.meta.title.clone(),
            });
            if let Some(stamp) = read(repo, id) {
                previous.insert(id.clone(), stamp);
            }
        }
        let raw = raw_blobs(repo, &inputs)?;
        let files = blobs(repo, &inputs[..paths.len()])?;
        let data = serde_json::to_vec(&("ktb-check-v1", &files, &raw, &decisions, &previous))
            .map_err(|e| Error::env(e.to_string()))?;
        let digest = ktesio_model::git_find_stdin(&repo.root, &["hash-object", "--stdin"], &data)?
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| Error::env("no review digest"))?;
        groups.push(ReviewGroup {
            digest: digest.trim().to_owned(),
            files,
            decisions,
            previous,
        });
    }
    Ok(DecisionReview { check, groups })
}

/// Validate every selection before writing. Stamp only the exact snapshot
/// compared above, so a later edit will still be reported by the next check.
pub fn confirm_reviewed(
    repo: &Repo,
    cfg: &ktesio_model::Config,
    store: &mut ktesio_store::Store,
    ids: &[String],
    expected: &str,
    note: &str,
) -> Result<Vec<ConfirmOut>> {
    if ids.is_empty() || note.trim().is_empty() || expected.trim().is_empty() {
        return Err(Error::usage(
            "select --confirm ID with --expect DIGEST and --note TEXT",
        ));
    }
    let review = review_decisions(repo, cfg, store)?;
    if !review.check.ok {
        return Err(Error::usage("fix check errors before confirming decisions"));
    }
    let mut group = review
        .groups
        .into_iter()
        .find(|g| g.digest == expected)
        .ok_or_else(|| Error::usage("review has changed; run ktb check --all --review again"))?;
    let mut selected = std::collections::BTreeSet::new();
    for id in ids {
        if !selected.insert(id) || !group.decisions.iter().any(|d| &d.id == id) {
            return Err(Error::usage(format!(
                "{id} is duplicated or outside the reviewed group"
            )));
        }
        let rel = stamp_path(repo, id)?;
        if repo.root.join(&rel).exists() && !group.previous.contains_key(id) {
            return Err(Error::usage(format!(
                "cannot read existing confirmation {rel}"
            )));
        }
    }
    let date = ktesio_model::today();
    ids.iter()
        .map(|id| {
            let mut stamp = group.previous.remove(id).unwrap_or_default();
            stamp.id = id.clone();
            stamp.date = date.clone();
            stamp.note = note.trim().to_owned();
            stamp.files.extend(group.files.clone());
            save(repo, &stamp, group.files.keys().cloned().collect())
        })
        .collect()
}
