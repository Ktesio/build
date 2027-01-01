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
    /// Exclude unrelated thread activity before focus or during a deferral.
    #[serde(default)]
    pub focused_at: u64,
    pub closed: bool,
    pub closure_log: Vec<(u64, String)>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub usage: Vec<serde_json::Value>,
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
    if let Some(o) = j.outcomes.iter().find(|o| !o.closed) {
        o.summary()?;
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
    if !crate::in_git(&repo.root) {
        return Ok(None);
    }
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
            if existing.closed {
                existing.focused_at = now();
            }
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
                focused_at: now(),
                closed: false,
                closure_log: Vec::new(),
                events: Vec::new(),
                usage: Vec::new(),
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

/// Event references identify evidence, never authority. A task may produce
/// many receipts but contributes at most one unit of supporting work.
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Proof,
    Attempt,
    Prerequisite,
    Verified,
    Merge,
    Check,
    Unconfirmed,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub task: String,
    pub kind: Kind,
    pub at: u64,
    pub stage: u64,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha: String,
}

impl Event {
    pub fn new(task: &str, kind: Kind, id: &str) -> Self {
        Self {
            id: id.trim().into(),
            task: task.into(),
            kind,
            at: 0,
            stage: 0,
            ms: 0,
            sha: String::new(),
        }
    }
}

#[derive(Default, Serialize)]
pub struct Summary<'a> {
    pub last_advanced_at: u64,
    pub proof: Option<&'a str>,
    pub stage: u64,
    pub misses: u64,
    pub prerequisites: u64,
    pub verify_ms: u64,
    pub observations: usize,
    pub last_event: Option<&'a Event>,
}

impl Outcome {
    pub fn summary(&self) -> Result<Summary<'_>> {
        let mut s = Summary {
            last_advanced_at: self.started_at,
            ..Default::default()
        };
        let mut ids = std::collections::BTreeSet::new();
        let mut work = std::collections::BTreeSet::new();
        let mut previous = self.started_at;
        let clock = now();
        for e in &self.events {
            if e.at < previous
                || e.at > clock
                || e.id.trim().is_empty()
                || e.id.len() > 256
                || !ids.insert(&e.id)
                || (e.kind == Kind::Proof) != (e.stage > 0)
            {
                return Err(Error::usage(
                    "expected ordered observations with unique references and a stage for proof only",
                ));
            }
            previous = e.at;
            s.last_event = Some(e);
            s.observations += 1;
            s.verify_ms = s.verify_ms.saturating_add(e.ms);
            match e.kind {
                Kind::Proof => {
                    if e.stage <= s.stage {
                        return Err(Error::usage("proof must advance the accepted stage"));
                    }
                    s.stage = e.stage;
                    s.last_advanced_at = e.at;
                    s.proof = Some(&e.id);
                    s.misses = 0;
                    s.prerequisites = 0;
                }
                Kind::Attempt | Kind::Unconfirmed => s.misses += 1,
                Kind::Prerequisite => s.prerequisites += 1,
                Kind::Verified | Kind::Merge => {
                    // A merge for the same task after proof is still the
                    // same preparation, even across a branch or squash.
                    if work.insert(&e.task) {
                        s.prerequisites += 1;
                    }
                }
                Kind::Check => {}
            }
        }
        Ok(s)
    }
}

/// Never attribute a slow operation to a parent selected while it ran.
pub fn update<T>(
    repo: &Repo,
    parent: &str,
    f: impl FnOnce(&mut Outcome) -> Result<T>,
) -> Result<T> {
    change(repo, |j| {
        let o = j
            .outcomes
            .iter_mut()
            .find(|o| o.parent == parent && !o.closed)
            .ok_or_else(|| {
                Error::usage("parent changed. Reconcile this observation with the original outcome")
            })?;
        f(o)
    })
}

pub fn observe(repo: &Repo, parent: &str, mut event: Event) -> Result<()> {
    update(repo, parent, |o| {
        if let Some(old) = o.events.iter().find(|e| e.id == event.id) {
            if old.kind == event.kind
                && old.stage == event.stage
                && old.task == event.task
                && old.sha == event.sha
            {
                return Ok(());
            }
            return Err(Error::usage(
                "this reference already identifies other evidence",
            ));
        }
        event.at = now();
        o.events.push(event);
        o.summary()?;
        Ok(())
    })
}
