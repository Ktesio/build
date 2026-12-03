//! `ktb record intent --supersedes ID --state S`: the same intent with
//! another status. Records are never edited, so the state changes by a
//! record that supersedes the old one and differs only in its `status-*`
//! tag, its body's own status lines (and its id). `status` reads the tag:
//! `done` is done, `on-hold` is never built next, `in-progress` is doing.

use std::path::Path;

use ktesio_model::{Error, Kind, RecordArgs, RecordOut, Repo, Result};
use serde::Serialize;

use crate::args::Args;

/// The states a person can give an intent. A dropped intent is superseded
/// by the decision that drops it instead.
pub const STATES: [&str; 4] = ["open", "in-progress", "on-hold", "done"];

/// The form that takes a new body, for messages.
const GENERAL: &str = "ktb record intent --supersedes ID --title T --tag ... < body";

/// What `--state` wrote. The body is always the old intent's (`kept`),
/// with its own status lines set to the new state.
#[derive(Debug, Serialize)]
pub struct Restated {
    #[serde(flatten)]
    pub out: RecordOut,
    pub body: &'static str,
    #[serde(skip_serializing_if = "is_zero")]
    pub status_lines: usize,
    /// How to give the intent another body.
    pub hint: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Restated {
    pub fn human(&self) -> String {
        let lines = match self.status_lines {
            0 => String::new(),
            1 => ", its status line set".to_string(),
            n => format!(", its {n} status lines set"),
        };
        format!(
            "{}  {}\nbody kept{lines}; {}\n",
            self.out.id, self.out.path, self.hint
        )
    }
}

pub fn run(cwd: &Path, a: &mut Args) -> Result<Restated> {
    let state = a.value("state")?.unwrap_or_default();
    let title = a.value("title")?;
    let supersedes = a.values("supersedes")?;
    let rest = a.rest().map_err(|e| {
        Error::usage(format!(
            "{e}: --state changes only the status and --title. For another body, tags or links, record the intent again: {GENERAL}"
        ))
    })?;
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
    // No stdin: the body is the old record's. An agent's shell leaves stdin
    // an open pipe that never closes, so reading it would never return.
    let repo = Repo::discover(cwd)?;
    restate(&repo, old, &state, title)
}

/// Write the record that supersedes intent `old` with `state`. A title
/// given replaces the old one; the body's own status lines take `state`;
/// everything else is kept.
pub fn restate(repo: &Repo, old: &str, state: &str, title: Option<String>) -> Result<Restated> {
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
    // An imported intent says its state is a person's: a re-import keeps
    // it while the document gives what it gave before.
    if !r.meta.source.is_empty() && !tags.iter().any(|t| t == crate::import::BY_HAND) {
        tags.push(crate::import::BY_HAND.to_string());
    }
    let (body, status_lines) = ktesio_model::set_status(&r.body, state);
    let out = ktesio_model::record(
        repo,
        RecordArgs {
            kind: Kind::Intent,
            title: title.unwrap_or_else(|| r.meta.title.clone()),
            body,
            links: r.meta.links.clone(),
            supersedes: vec![old.to_string()],
            paths: r.meta.paths.clone(),
            tags: tags.clone(),
            subject: r.meta.subject.clone(),
            source: r.meta.source.clone(),
            tracker: Some(r.meta.tracker.clone()),
            ..Default::default()
        },
    )?;
    let tags: String = tags.iter().map(|t| format!(" --tag {t}")).collect();
    let hint = format!(
        "for another body, record it again: ktb record intent --supersedes {} --title T{tags} < body",
        out.id
    );
    Ok(Restated {
        out,
        body: "kept",
        status_lines,
        hint,
    })
}
