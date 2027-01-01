//! Clone-local observations. This journal cannot grant execution, settle a
//! bill or satisfy a verification. Linked worktrees share Git's common dir.
use crate::{Error, Repo, Result, git, git_dirs, lock_file, write_atomic};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub parent: String,
    pub aliases: Vec<String>,
    pub condition: String,
    pub started_at: u64,
    pub closed: bool,
    pub closure_log: Vec<(u64, String)>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    outcomes: Vec<Outcome>,
}

fn path(repo: &Repo) -> Result<PathBuf> {
    crate::own_checkout(&repo.root)?;
    let dir = match git_dirs(&repo.root) {
        Some(dirs) => dirs.common_dir,
        None => {
            let dir = git(
                &repo.root,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?;
            PathBuf::from(dir.trim_end_matches(['\r', '\n']))
        }
    };
    Ok(dir.join("ktb-outcomes.json"))
}

fn read(p: &Path) -> Result<Journal> {
    match fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Journal::default()),
        Err(e) => return Err(e.into()),
        Ok(meta) if !meta.is_file() => {
            return Err(Error::usage("expected a regular outcome journal"));
        }
        _ => {}
    }
    let j: Journal = serde_json::from_slice(&fs::read(p)?)
        .map_err(|e| Error::usage(format!("invalid outcome journal: {e}")))?;
    if j.outcomes.iter().filter(|o| !o.closed).count() > 1
        || j.outcomes.iter().any(|o| {
            !crate::valid_id(&o.parent)
                || !o.aliases.contains(&o.parent)
                || !o.aliases.iter().all(|id| crate::valid_id(id))
                || o.started_at > now()
        })
    {
        return Err(Error::usage("invalid parent outcome or clock"));
    }
    Ok(j)
}

fn change<T>(repo: &Repo, f: impl FnOnce(&mut Journal) -> Result<T>) -> Result<T> {
    let p = path(repo)?;
    let _guard = lock_file(&p.with_extension("lock"), Duration::from_secs(2))?
        .ok_or_else(|| Error::usage("shared outcome busy"))?;
    let mut j = read(&p)?;
    let out = f(&mut j)?;
    let bytes = serde_json::to_vec(&j).map_err(|e| Error::env(e.to_string()))?;
    write_atomic(&p, &bytes)?;
    Ok(out)
}

pub fn active(repo: &Repo) -> Result<Option<Outcome>> {
    Ok(read(&path(repo)?)?.outcomes.into_iter().find(|o| !o.closed))
}

pub fn focus(repo: &Repo, aliases: &[String], condition: &str, started_at: u64) -> Result<()> {
    change(repo, |j| {
        let parent = aliases
            .first()
            .ok_or_else(|| Error::usage("missing parent intent"))?;
        let matches = |o: &Outcome| o.aliases.iter().any(|a| aliases.contains(a));
        if j.outcomes.iter().filter(|o| matches(o)).count() > 1 {
            return Err(Error::usage(
                "multiple parent histories for this intent. Reconcile them before resuming",
            ));
        }
        if let Some(other) = j.outcomes.iter().find(|o| !o.closed && !matches(o)) {
            return Err(Error::usage(format!(
                "already following {}. Close it explicitly before switching outcomes",
                other.parent
            )));
        }
        if let Some(existing) = j.outcomes.iter_mut().find(|o| matches(o)) {
            existing.closed = false;
            existing.aliases.extend_from_slice(aliases);
            existing.aliases.sort();
            existing.aliases.dedup();
        } else {
            j.outcomes.push(Outcome {
                parent: parent.into(),
                aliases: aliases.to_vec(),
                condition: condition.into(),
                started_at,
                closed: false,
                closure_log: Vec::new(),
            });
        }
        Ok(())
    })
}

pub fn close(repo: &Repo, parent: &str, evidence: &str) -> Result<()> {
    change(repo, |j| {
        if evidence.trim().is_empty() {
            return Err(Error::usage(
                "supply an evidence reference or reason for deferral",
            ));
        }
        let o = j
            .outcomes
            .iter_mut()
            .find(|o| o.aliases.iter().any(|a| a == parent) && !o.closed)
            .ok_or_else(|| Error::usage("expected the current parent intent"))?;
        o.closure_log.push((now(), evidence.trim().into()));
        o.closed = true;
        Ok(())
    })
}
