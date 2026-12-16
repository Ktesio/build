//! `ktb check --confirm <id>`: a person read a `stale` record and the
//! change under it and found it still true. The answer is kept in
//! `.ktesio/confirmed/<id>.toml`, committed with the repo: each changed file
//! under the record with its git blob id then. `check` leaves out a file
//! whose content is still that blob, so the warning comes back only when
//! the file changes again. The record itself is never edited.

use std::collections::BTreeMap;

use ktesio_model::{Error, Kind, Repo, Result, git, path_matches};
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

/// The git blob id of each file as it is now, empty for a missing one;
/// `None` when git cannot tell.
fn blobs(repo: &Repo, files: &[&str]) -> Option<BTreeMap<String, String>> {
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
        return Some(m);
    }
    let mut args = vec!["hash-object", "--"];
    args.extend(&here);
    let out = git(&repo.root, &args)?;
    let ids: Vec<&str> = out.lines().collect();
    if ids.len() != here.len() {
        return None;
    }
    for (f, id) in here.iter().zip(ids) {
        m.insert(f.to_string(), id.to_string());
    }
    Some(m)
}

fn read(repo: &Repo, id: &str) -> Option<Stamp> {
    let t = std::fs::read_to_string(repo.root.join(DIR).join(format!("{id}.toml"))).ok()?;
    toml::from_str(&t).ok()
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
    let Some(now) = blobs(repo, &known) else {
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
        let since = format!("--since={}", r.meta.created);
        if let Some(log) = git(
            &repo.root,
            &["log", &since, "--name-only", "--format=\x01%cs"],
        ) {
            let mut day = "";
            for l in log.lines() {
                if let Some(d) = l.strip_prefix('\x01') {
                    day = d;
                } else if !l.is_empty() && day > r.meta.created.as_str() && under(l) {
                    files.push(l.to_string());
                }
            }
        }
    }
    files.sort();
    files.dedup();
    // New records are no change to it, as `check` reads them.
    crate::check::drop_new_records(repo, r, &mut files, &mut Default::default());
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
        files: blobs(repo, &refs)
            .ok_or_else(|| Error::usage("git could not read the changed files"))?,
    };
    let rel = format!("{DIR}/{id}.toml");
    let p = repo.root.join(&rel);
    std::fs::create_dir_all(p.parent().expect("has a folder"))?;
    let text = toml::to_string(&stamp).map_err(|e| Error::usage(e.to_string()))?;
    std::fs::write(
        &p,
        format!("# `ktb check --confirm {id}`: still true for these files as they are.\n{text}"),
    )?;
    Ok(ConfirmOut {
        id: id.to_string(),
        path: rel,
        files,
    })
}
