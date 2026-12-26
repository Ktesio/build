//! `ktb record intent --supersedes ID --state S`: the same intent with
//! another status. Records are never edited, so the state changes by a
//! record that supersedes the old one and differs only in its `status-*`
//! tag, its body's own status lines (and its id). `status` reads the tag
//! through the flags of the repo's statuses (`[[status]]` in ktesio.toml,
//! else open, in-progress, on-hold and done).
//!
//! `ktb record intent --map-status [OLD=NEW ...] [--write]` restates every
//! active intent whose tag says OLD: a dry run unless `--write`.

use std::path::Path;

use ktesio_model::{
    Config, Error, Kind, Record, RecordArgs, RecordOut, Repo, Result, Statuses, status_word,
};
use serde::Serialize;

use crate::args::Args;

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
    /// The id given, when it was restated already and this record
    /// supersedes its live intent instead.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub resolved_from: String,
    /// How to give the intent another body.
    pub hint: String,
    /// Intents this moved on: dependents whose last dependency it finished
    /// (`deps-done`), written to the tree.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deps_moved: Vec<ktesio_model::Move>,
    /// A dependent not moved, as a newer ktb wrote what this one does not
    /// know in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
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
        let from = if self.resolved_from.is_empty() {
            String::new()
        } else {
            format!(
                "{} was restated already: this supersedes its live intent\n",
                self.resolved_from
            )
        };
        let moved: String = self
            .deps_moved
            .iter()
            .map(|m| format!("moved     {} {} -> {} on {}\n", m.id, m.from, m.to, m.event))
            .collect();
        let warning = match &self.warning {
            Some(w) => format!("warning: {w}\n"),
            None => String::new(),
        };
        format!(
            "{}  {}\n{from}body kept{lines}; {}\n{moved}{warning}",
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
    let repo = Repo::discover(cwd)?;
    let statuses = Statuses::of(&Config::load(&repo.root)?);
    let Some(status) = statuses.resolve(&state) else {
        return Err(Error::usage(format!(
            "--state takes {}; to drop an intent, supersede it with a decision that says why",
            statuses.takes()
        )));
    };
    let [old] = supersedes.as_slice() else {
        return Err(Error::usage("--state needs one --supersedes ID"));
    };
    let name = status.name.clone();
    restate_live(&repo, &statuses, &name, old, title, None)
}

/// Restate the live intent `old` stands for with status `state`, all under
/// the moves lock: no move written meanwhile can leave `old` with a second
/// live successor. A move written before the lock is taken is followed
/// (`resolved_from`). `wait` overrides the lock's 30 s wait.
pub(crate) fn restate_live(
    repo: &Repo,
    statuses: &Statuses,
    state: &str,
    old: &str,
    title: Option<String>,
    wait: Option<std::time::Duration>,
) -> Result<Restated> {
    let lock = match wait {
        Some(w) => ktesio_model::MovesLock::take_within(&repo.root, w)?,
        None => ktesio_model::MovesLock::take(&repo.root)?,
    };
    // No stdin: the body is the old record's. An agent's shell leaves stdin
    // an open pipe that never closes, so reading it would never return.
    let (all, _) = repo.load(&Kind::ALL)?;
    let live = live_of(&all, old)?;
    // Dependents may move on `deps-done`: what they read before.
    let deps_moves = statuses
        .list
        .iter()
        .any(|s| s.on.iter().any(|(e, _)| e == "deps-done"));
    let before = deps_moves.then(|| facts(repo, &all)).transpose()?;
    let mut out = restate(repo, find(&all, live)?, state, title, true)?;
    if live != old {
        out.resolved_from = old.to_string();
    }
    if let Some(before) = before {
        let (all, _) = repo.load(&Kind::ALL)?;
        let seen = ktesio_model::Seen {
            after: facts(repo, &all)?,
            before,
            only: Some(&["deps-done"]),
            ..Default::default()
        };
        let due = ktesio_model::due(statuses, &all, &seen);
        let wrote = ktesio_model::write_moves_held(repo, &lock, &due, &out.out.id)?;
        out.deps_moved = wrote.moved;
        out.warning = ktesio_model::keep_moves(repo, &wrote.kept, Some(&lock));
    }
    Ok(out)
}

/// What the intents' statuses move on, as the work tree has it. With no git
/// repo nothing is committed or cited.
fn facts(
    repo: &Repo,
    all: &[Record],
) -> Result<std::collections::HashMap<String, ktesio_model::Facts>> {
    let view = ktesio_model::View::Work { msg: "" };
    match ktesio_model::try_facts(&repo.root, all, view) {
        Err(_) if !ktesio_model::in_git(&repo.root) => {
            Ok(ktesio_model::facts(&repo.root, all, view))
        }
        f => Ok(f?),
    }
}

fn find<'a>(all: &'a [Record], id: &str) -> Result<&'a Record> {
    all.iter()
        .find(|r| r.meta.id == id && r.meta.kind == Kind::Intent)
        .ok_or_else(|| Error::usage(format!("unknown intent {id}")))
}

/// The live intent `old` stands for: itself, or the intent at the end of
/// its restate chain. Refused when a record of another kind superseded it
/// (a decision that dropped it), or when the chain forks (a split): the
/// caller names the part.
fn live_of<'a>(all: &'a [Record], old: &'a str) -> Result<&'a str> {
    find(all, old)?;
    let mut live = old;
    for _ in 0..64 {
        let by: Vec<&Record> = all
            .iter()
            .filter(|x| x.meta.supersedes.iter().any(|s| s == live))
            .collect();
        match by.as_slice() {
            [] => return Ok(live),
            [one] if one.meta.kind == Kind::Intent => live = one.meta.id.as_str(),
            [one] => {
                return Err(Error::usage(format!(
                    "{live} is superseded by {} {}; restate an intent that is still current",
                    one.meta.kind.as_str(),
                    one.meta.id
                )));
            }
            many => {
                let ids: Vec<&str> = many.iter().map(|r| r.meta.id.as_str()).collect();
                return Err(Error::usage(format!(
                    "{live} is superseded by {}; restate the one you mean",
                    ids.join(", ")
                )));
            }
        }
    }
    Err(Error::usage(format!("{old}: its supersedes chain loops")))
}

/// Write the record that supersedes intent `r` with status `state` (a
/// defined name). A title given replaces the old one; the body's own status
/// lines take `state`; everything else is kept. `by_hand` marks an imported
/// intent's state as a person's (a re-import keeps it while the document
/// gives what it gave before); a mapping of old words keeps the marks.
pub fn restate(
    repo: &Repo,
    r: &Record,
    state: &str,
    title: Option<String>,
    by_hand: bool,
) -> Result<Restated> {
    let mut tags: Vec<String> = r
        .meta
        .tags
        .iter()
        // A person's state, or a rename: no longer a ktb move.
        .filter(|t| !t.starts_with("status-") && *t != ktesio_model::MOVED_BY_KTB)
        .cloned()
        .collect();
    tags.push(format!("status-{state}"));
    if by_hand && !r.meta.source.is_empty() && !tags.iter().any(|t| t == crate::import::BY_HAND) {
        tags.push(crate::import::BY_HAND.to_string());
    }
    let (body, status_lines) =
        ktesio_model::set_status(&ktesio_model::strip_moved(&r.body, &r.meta.tags), state);
    let out = ktesio_model::record(
        repo,
        RecordArgs {
            kind: Kind::Intent,
            title: title.unwrap_or_else(|| r.meta.title.clone()),
            body,
            links: r.meta.links.clone(),
            supersedes: vec![r.meta.id.clone()],
            paths: r.meta.paths.clone(),
            tags: tags.clone(),
            subject: r.meta.subject.clone(),
            source: r.meta.source.clone(),
            tracker: Some(r.meta.tracker.clone()),
            copied: true,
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
        resolved_from: String::new(),
        hint,
        deps_moved: Vec::new(),
        warning: None,
    })
}

/// One OLD=NEW pair and the active intents it restates.
#[derive(Debug, Serialize)]
pub struct Pair {
    pub from: String,
    pub to: String,
    /// `given` (an OLD=NEW argument) or `alias` (OLD is an alias of NEW).
    pub by: &'static str,
    /// How many intents it restates.
    pub count: usize,
    /// The first twenty of them, oldest first.
    pub intents: Vec<String>,
}

/// A status word on active intents that names no status and no pair maps.
#[derive(Debug, Serialize)]
pub struct Unmapped {
    pub word: String,
    pub count: usize,
    /// Up to ten of them.
    pub intents: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Moved {
    pub from: String,
    pub to: String,
}

/// An intent with a defined status tag and an undefined one: left alone.
#[derive(Debug, Serialize)]
pub struct Both {
    pub id: String,
    pub status: String,
    pub word: String,
}

/// What `--map-status` found and, with `--write`, restated.
#[derive(Debug, Serialize)]
pub struct Mapped {
    pub write: bool,
    pub map: Vec<Pair>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unmapped: Vec<Unmapped>,
    /// Intents that carry a defined status besides an undefined word: not
    /// restated, so their status stays; `--state` settles each (first 20).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub both: Vec<Both>,
    /// How many intents are left alone that way.
    #[serde(skip_serializing_if = "is_zero")]
    pub both_count: usize,
    /// How many intents `--write` restated.
    #[serde(skip_serializing_if = "is_zero")]
    pub written: usize,
    /// Old id to new id, for the first 20 intents written.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restated: Vec<Moved>,
    pub next: String,
}

impl Mapped {
    pub fn human(&self) -> String {
        let mut s = String::new();
        for p in &self.map {
            s.push_str(&format!(
                "{} -> {}  {} intent(s){}\n",
                p.from,
                p.to,
                p.count,
                match (p.by, p.count) {
                    ("alias", _) => " (alias)".to_string(),
                    (_, 0) => format!(": no live intent carries status-{}", p.from),
                    _ => String::new(),
                }
            ));
        }
        for u in &self.unmapped {
            s.push_str(&format!(
                "{}  {} intent(s), no status: give {}=NEW\n",
                u.word, u.count, u.word
            ));
        }
        for b in &self.both {
            s.push_str(&format!(
                "{}  status-{} and status-{}: left alone; restate it with --state\n",
                b.id, b.status, b.word
            ));
        }
        if self.map.is_empty() && self.unmapped.is_empty() && self.both.is_empty() {
            s.push_str("every status tag names a defined status\n");
        }
        s.push_str(&format!("{}\n", self.next));
        s
    }
}

pub fn map_status(cwd: &Path, a: &mut Args) -> Result<Mapped> {
    let write = a.flag("write");
    let rest = a.rest()?;
    let Some((_, pairs)) = rest.split_first().filter(|(k, _)| k.as_str() == "intent") else {
        return Err(Error::usage(
            "usage: ktb record intent --map-status [OLD=NEW ...] [--write]",
        ));
    };
    map_in(&Repo::discover(cwd)?, pairs, write)
}

/// `--map-status` on `repo`, with the OLD=NEW `pairs` given.
fn map_in(repo: &Repo, pairs: &[String], write: bool) -> Result<Mapped> {
    let statuses = Statuses::of(&Config::load(&repo.root)?);
    let mut given: Vec<(String, String)> = Vec::new();
    for p in pairs {
        let Some((old, new)) = p.split_once('=') else {
            return Err(Error::usage(format!(
                "--map-status takes OLD=NEW pairs, not {p:?}"
            )));
        };
        let old = status_word(old);
        let Some(to) = statuses.resolve(new) else {
            return Err(Error::usage(format!(
                "{new:?} names no status; NEW takes {}",
                statuses.takes()
            )));
        };
        if old.is_empty() || old == to.name {
            return Err(Error::usage(format!("{p:?} maps a status to itself")));
        }
        if given.iter().any(|(o, _)| *o == old) {
            return Err(Error::usage(format!("{old} is mapped twice")));
        }
        given.push((old, to.name.clone()));
    }
    let (all, _) = repo.load(&Kind::ALL)?;
    let gone: std::collections::HashSet<&str> = all
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let mut live: Vec<&Record> = all
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !gone.contains(r.meta.id.as_str()))
        .collect();
    live.sort_by(|a, b| (&a.meta.created, &a.meta.id).cmp(&(&b.meta.created, &b.meta.id)));
    let mut map: Vec<Pair> = given
        .iter()
        .map(|(o, n)| Pair {
            from: o.clone(),
            to: n.clone(),
            by: "given",
            count: 0,
            intents: Vec::new(),
        })
        .collect();
    let mut unmapped: Vec<Unmapped> = Vec::new();
    let mut both: Vec<Both> = Vec::new();
    let mut both_count = 0;
    // Each intent is mapped by its first status word that a pair names.
    let mut todo: Vec<(&Record, String)> = Vec::new();
    for r in &live {
        let words: Vec<&str> = r
            .meta
            .tags
            .iter()
            .filter_map(|t| t.strip_prefix("status-"))
            .collect();
        // A defined status beside an undefined word: mapping the word would
        // drop the status the intent has. Unless a pair names that status.
        let defined = words.iter().find(|w| statuses.get(w).is_some());
        let named = defined.is_some_and(|d| given.iter().any(|(o, _)| o == d));
        if let (Some(d), false) = (defined, named) {
            if let Some(w) = statuses.undefined(&r.meta.tags).first() {
                both_count += 1;
                if both.len() < 20 {
                    both.push(Both {
                        id: r.meta.id.clone(),
                        status: d.to_string(),
                        word: w.to_string(),
                    });
                }
            }
            continue;
        }
        let mut done = false;
        for w in &words {
            let to = match map.iter().position(|p| p.from == *w) {
                Some(i) => Some(i),
                None if statuses.get(w).is_none() => statuses.resolve(w).map(|s| {
                    map.push(Pair {
                        from: w.to_string(),
                        to: s.name.clone(),
                        by: "alias",
                        count: 0,
                        intents: Vec::new(),
                    });
                    map.len() - 1
                }),
                None => None,
            };
            if let Some(i) = to {
                map[i].count += 1;
                if map[i].intents.len() < 20 {
                    map[i].intents.push(r.meta.id.clone());
                }
                todo.push((r, map[i].to.clone()));
                done = true;
                break;
            }
        }
        if done {
            continue;
        }
        for w in statuses.undefined(&r.meta.tags) {
            match unmapped.iter_mut().find(|u| u.word == *w) {
                Some(u) => {
                    u.count += 1;
                    if u.intents.len() < 10 {
                        u.intents.push(r.meta.id.clone());
                    }
                }
                None => unmapped.push(Unmapped {
                    word: w.to_string(),
                    count: 1,
                    intents: vec![r.meta.id.clone()],
                }),
            }
        }
    }
    let mut restated = Vec::new();
    let mut written = 0;
    if write {
        // All or none: the first one refused would leave the rest half done.
        let old: Vec<String> = todo.iter().map(|(r, _)| r.meta.id.clone()).collect();
        repo.refuse_rewrite(&old)?;
        for (r, to) in &todo {
            let out = restate(repo, r, to, None, false).map_err(|e| {
                Error::env(format!(
                    "{e}; {written} of {} intent(s) were restated before it: run the dry run again to see what is left",
                    todo.len()
                ))
            })?;
            written += 1;
            if restated.len() < 20 {
                restated.push(Moved {
                    from: r.meta.id.clone(),
                    to: out.out.id,
                });
            }
        }
    }
    let n = todo.len();
    let left = if both_count > 0 {
        format!(
            "; {both_count} intent(s) under `both` keep their status: drop the old word with `ktb record intent --supersedes ID --state S`"
        )
    } else {
        String::new()
    };
    let next = if write && n > 0 {
        format!("restated {n} intent(s); commit .ktesio/{left}")
    } else if n == 0 {
        if unmapped.is_empty() {
            format!("nothing to map{left}")
        } else {
            format!("give OLD=NEW for each word above, then --write{left}")
        }
    } else {
        let args: String = map
            .iter()
            .filter(|p| p.by == "given")
            .map(|p| format!(" {}={}", p.from, p.to))
            .collect();
        format!(
            "dry run: nothing written; after the person's yes, `ktb record intent --map-status{args} --write` restates these {n} intent(s){left}"
        )
    };
    Ok(Mapped {
        write,
        map,
        unmapped,
        both,
        both_count,
        written,
        restated,
        next,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A temp folder, removed when the test ends however it ends.
    struct Tmp(std::path::PathBuf);

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn intent(repo: &Repo, status: &str, supersedes: Vec<String>) -> String {
        ktesio_model::record(
            repo,
            RecordArgs {
                kind: Kind::Intent,
                title: "Work".to_string(),
                body: "Why.\nac1: it works\n".to_string(),
                supersedes,
                tags: vec![format!("status-{status}")],
                ..Default::default()
            },
        )
        .unwrap()
        .id
    }

    /// int-ax39nt#ac4: `--map-status --write` restating 100 of 300 intents
    /// parses the intents once, about 300 times in all, not once more for
    /// each restatement (about 35,000). The files are new, so every load
    /// that is made parses the whole kind again.
    #[test]
    fn a_bulk_restate_parses_the_intents_once() {
        let dir = std::env::temp_dir().join(format!("ktb-restate-bulk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".ktesio/intents")).unwrap();
        std::fs::write(dir.join("ktesio.toml"), "").unwrap();
        let _tmp = Tmp(dir.clone());
        let setup = Repo::new(&dir);
        for i in 0..300 {
            let word = if i % 3 == 0 { "todo" } else { "open" };
            let meta = ktesio_model::Meta {
                id: String::new(),
                kind: Kind::Intent,
                title: format!("Work {i}"),
                created: String::new(),
                links: vec![],
                supersedes: vec![],
                paths: vec![format!("src/{i}.rs")],
                tags: vec![format!("status-{word}")],
                subject: String::new(),
                source: String::new(),
                tracker: String::new(),
                check: String::new(),
                severity: String::new(),
                confidence: None,
                leash: None,
            };
            setup.create(meta, "Why.\nac1: it works\n").unwrap();
        }

        let repo = Repo::new(&dir);
        let out = map_in(&repo, &["todo=in-progress".to_string()], true).unwrap();
        assert_eq!(out.written, 100);
        let parsed = repo.parsed();
        assert!(parsed <= 400, "{parsed} parses for 100 restatements");

        let (all, _) = repo.load(&[Kind::Intent]).unwrap();
        assert_eq!(all.len(), 400);
        let new = all
            .iter()
            .find(|r| r.meta.id == out.restated[0].to)
            .unwrap();
        assert!(new.meta.tags.contains(&"status-in-progress".to_string()));
        assert_eq!(new.meta.paths.len(), 1);
    }

    /// int-ax39nt#ac2: while a writer holds the moves lock and writes a
    /// move Y of intent X, restating X ends in an error and writes nothing,
    /// so X keeps one live successor, Y. Once the lock is let go, restating
    /// X follows the move and supersedes Y.
    #[test]
    fn a_restate_waits_for_the_moves_lock() {
        let dir = std::env::temp_dir().join(format!("ktb-restate-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".ktesio/intents")).unwrap();
        let _tmp = Tmp(dir.clone());
        let repo = Repo::new(&dir);
        let statuses = Statuses::of(&Config::default());
        let x = intent(&repo, "open", Vec::new());

        let held = ktesio_model::MovesLock::take(&repo.root).unwrap();
        let wait = Some(Duration::from_millis(60));
        let e = restate_live(&repo, &statuses, "done", &x, None, wait)
            .expect_err("restated under a held lock");
        assert!(e.msg().contains("moves.lock"), "{}", e.msg());
        let y = intent(&repo, "in-progress", vec![x.clone()]);
        drop(held);

        let by = |id: &str| -> Vec<String> {
            let (all, _) = repo.load(&Kind::ALL).unwrap();
            all.iter()
                .filter(|r| r.meta.supersedes.iter().any(|s| s == id))
                .map(|r| r.meta.id.clone())
                .collect()
        };
        assert_eq!(by(&x), std::slice::from_ref(&y));

        // Not ZERO: a test forking a child at this moment holds a copy of
        // the descriptor until its exec closes it.
        let wait = Some(Duration::from_secs(2));
        let out = restate_live(&repo, &statuses, "done", &x, None, wait).unwrap();
        assert_eq!(out.resolved_from, x);
        assert_eq!(by(&x), std::slice::from_ref(&y));
        assert_eq!(by(&y), [out.out.id]);
    }
}
