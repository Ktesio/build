//! `ktb record intent --supersedes ID --state S`: the same intent with
//! another status. Records are never edited, so the state changes by a
//! record that supersedes the old one and differs only in its `status-*`
//! tag (and its id). `status` reads the tag: `done` is done, `on-hold` is
//! never built next, `in-progress` is doing.

use std::io::{IsTerminal, Read};
use std::path::Path;

use ktesio_model::{Error, Kind, RecordArgs, RecordOut, Repo, Result};

use crate::args::Args;

/// The states a person can give an intent. A dropped intent is superseded
/// by the decision that drops it instead.
pub const STATES: [&str; 4] = ["open", "in-progress", "on-hold", "done"];

pub fn run(cwd: &Path, a: &mut Args) -> Result<RecordOut> {
    let state = a.value("state")?.unwrap_or_default();
    let title = a.value("title")?;
    let supersedes = a.values("supersedes")?;
    let rest = a.rest()?;
    if rest != ["intent"] {
        return Err(Error::usage(
            "--state restates an intent: ktb record intent --supersedes ID --state S",
        ));
    }
    if !STATES.contains(&state.as_str()) {
        return Err(Error::usage(format!(
            "--state takes {}; to drop an intent, supersede it with a decision that says why",
            STATES.join(", ")
        )));
    }
    let [old] = supersedes.as_slice() else {
        return Err(Error::usage("--state needs one --supersedes ID"));
    };
    let mut body = String::new();
    if !std::io::stdin().is_terminal() {
        std::io::stdin().read_to_string(&mut body)?;
    }
    let repo = Repo::discover(cwd)?;
    restate(&repo, old, &state, title, body)
}

/// Write the record that supersedes intent `old` with `state`. A title or
/// body given replaces the old one; everything else is kept.
pub fn restate(
    repo: &Repo,
    old: &str,
    state: &str,
    title: Option<String>,
    body: String,
) -> Result<RecordOut> {
    // Every kind: a decision may have superseded it (a dropped document).
    let (all, _) = repo.load(&Kind::ALL)?;
    let Some(r) = all
        .iter()
        .find(|r| r.meta.id == old && r.meta.kind == Kind::Intent)
    else {
        return Err(Error::usage(format!("unknown intent {old}")));
    };
    if let Some(by) = all
        .iter()
        .find(|x| x.meta.supersedes.iter().any(|s| s == old))
    {
        return Err(Error::usage(format!(
            "{old} is superseded by {}; restate that one",
            by.meta.id
        )));
    }
    let mut tags: Vec<String> = r
        .meta
        .tags
        .iter()
        .filter(|t| !t.starts_with("status-"))
        .cloned()
        .collect();
    tags.push(format!("status-{state}"));
    ktesio_model::record(
        repo,
        RecordArgs {
            kind: Kind::Intent,
            title: title.unwrap_or_else(|| r.meta.title.clone()),
            body: if body.trim().is_empty() {
                r.body.clone()
            } else {
                body
            },
            links: r.meta.links.clone(),
            supersedes: vec![old.to_string()],
            paths: r.meta.paths.clone(),
            tags,
            subject: r.meta.subject.clone(),
            source: r.meta.source.clone(),
            tracker: r.meta.tracker.clone(),
            ..Default::default()
        },
    )
}
