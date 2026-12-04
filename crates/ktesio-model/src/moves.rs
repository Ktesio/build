//! Moves: a status's `on = { <event> = "<status>" }` moves an intent out
//! of it when a ktb command sees that event happen. Each move is a
//! restatement like `--state`, marked as ktb's work: tag `moved-by-ktb`
//! and a body line `Moved: from -> to on event (ref)`.
//!
//! Edge-triggered: an event fires when its condition turns true between two
//! views a command compares (before and after a commit, the last commit
//! `sync` saw and HEAD, the records before and after a `--state`), or when
//! a command does it (`plan` opens a slice, a slice closes, a task stops).
//! A condition already true when the intent entered its status moves
//! nothing, and the new status's own moves wait for a later event.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use crate::error::Result;
use crate::progress::{Facts, View, facts};
use crate::record::{Kind, Record, Repo};
use crate::status::{EVENTS, Statuses};
use crate::util::git;

/// The tag of a record a move wrote.
pub const MOVED_BY_KTB: &str = "moved-by-ktb";

/// Where `sync` remembers the last HEAD it moved intents for.
const MARK: &str = ".ktesio/cache/moved";

/// One move written.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Move {
    /// The intent record moved, and the record that moved it.
    pub from_id: String,
    pub id: String,
    pub from: String,
    pub to: String,
    pub event: String,
    /// The commit or slice the event came from, when known.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
    /// The record file written.
    pub path: String,
}

/// A `Moved:` line ktb writes at the end of a body.
pub fn moved_line(line: &str) -> Option<(&str, &str, &str, &str)> {
    let rest = line.trim_end().strip_prefix("Moved: ")?;
    let (from, rest) = rest.split_once(" -> ")?;
    let (to, rest) = rest.split_once(" on ")?;
    let (event, at) = match rest.split_once(" (") {
        Some((e, a)) => (e, a.strip_suffix(')')?),
        None => (rest, ""),
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    (word(from) && word(to) && EVENTS.contains(&event)).then_some((from, to, event, at))
}

/// `body` without the `Moved:` lines a move wrote.
pub fn strip_moved(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for piece in body.split_inclusive('\n') {
        if moved_line(piece.trim_end_matches(['\n', '\r'])).is_none() {
            out.push_str(piece);
        }
    }
    out
}

/// The move a record says it is: (from, event, ref), when it carries the
/// mark and its line.
pub fn moved_of(r: &Record) -> Option<(String, String, String)> {
    if !r.meta.tags.iter().any(|t| t == MOVED_BY_KTB) {
        return None;
    }
    r.body.lines().rev().find_map(|l| {
        moved_line(l).map(|(f, _, e, a)| (f.to_string(), e.to_string(), a.to_string()))
    })
}

/// Whether any status has a move: none, and ktb never writes one.
pub fn any(statuses: &Statuses) -> bool {
    statuses.list.iter().any(|s| !s.on.is_empty())
}

fn fired(e: &str, b: &Facts, a: &Facts) -> bool {
    match e {
        "committed" => !b.committed && a.committed,
        "checks-cited" => !b.cited && a.cited,
        "built" => !b.built && a.built,
        "deps-done" => !b.deps_done && a.deps_done,
        _ => false,
    }
}

/// What one command saw: facts before and after, per live intent, and the
/// events it did itself, per live intent.
#[derive(Default)]
pub struct Seen<'a> {
    pub before: HashMap<String, Facts>,
    pub after: HashMap<String, Facts>,
    /// Facts before, for intents that entered their status later than the
    /// shared `before` (sync reads them at that commit).
    pub own_before: HashMap<String, Facts>,
    pub local: Vec<(String, &'a str)>,
    /// Only these events count (record --state: `deps-done`).
    pub only: Option<&'a [&'a str]>,
    /// Intents left alone (their record is not committed yet, for sync).
    pub skip: HashSet<String>,
}

/// One move due: the live intent `rec`, in status `from`, goes to `to`
/// because `event` happened.
#[derive(Clone, Debug)]
pub struct Due<'r> {
    pub rec: &'r Record,
    pub from: String,
    pub to: String,
    pub event: String,
}

/// The moves due: for each live intent whose status lists a fired event,
/// the first such event in the status's `on` table order. One per intent,
/// so moves never chain.
pub fn due<'r>(statuses: &Statuses, records: &'r [Record], seen: &Seen) -> Vec<Due<'r>> {
    let gone: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let mut out = Vec::new();
    for r in records
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !gone.contains(r.meta.id.as_str()))
    {
        let id = r.meta.id.as_str();
        if seen.skip.contains(id) {
            continue;
        }
        let Some(s) = statuses.of_tags(&r.meta.tags).find(|s| !s.on.is_empty()) else {
            continue;
        };
        let none = Facts::default();
        let b = seen
            .own_before
            .get(id)
            .or_else(|| seen.before.get(id))
            .unwrap_or(&none);
        let a = seen.after.get(id).unwrap_or(&none);
        let hit = s.on.iter().find(|(e, to)| {
            *to != s.name
                && EVENTS.contains(&e.as_str())
                && seen.only.is_none_or(|o| o.contains(&e.as_str()))
                && (fired(e, b, a) || seen.local.iter().any(|(i, l)| i == id && l == e))
        });
        if let Some((e, to)) = hit {
            out.push(Due {
                rec: r,
                from: s.name.clone(),
                to: to.clone(),
                event: e.clone(),
            });
        }
    }
    out
}

/// Write each move as a restatement of its intent: the status tag, the
/// body's status lines, the mark and the `Moved:` line. `at` names the
/// commit or slice the event came from, when known.
pub fn write(repo: &Repo, due: &[Due], at: &str) -> Result<Vec<Move>> {
    let mut out = Vec::new();
    write_into(repo, due, at, &mut out)?;
    Ok(out)
}

/// [`write`], pushing each move to `out` as it is written, so a caller
/// can undo the ones already on disk when a later one fails.
pub fn write_into(repo: &Repo, due: &[Due], at: &str, out: &mut Vec<Move>) -> Result<()> {
    for Due {
        rec: r,
        from,
        to,
        event,
    } in due
    {
        let mut tags: Vec<String> = r
            .meta
            .tags
            .iter()
            .filter(|t| !t.starts_with("status-") && *t != MOVED_BY_KTB && *t != "state-by-hand")
            .cloned()
            .collect();
        tags.push(format!("status-{to}"));
        tags.push(MOVED_BY_KTB.to_string());
        let (mut body, _) = crate::record::set_status(&strip_moved(&r.body), to);
        if !body.ends_with('\n') {
            body.push('\n');
        }
        let said = if at.is_empty() {
            String::new()
        } else {
            format!(" ({at})")
        };
        body.push_str(&format!("Moved: {from} -> {to} on {event}{said}\n"));
        let w = crate::ops::record(
            repo,
            crate::ops::RecordArgs {
                kind: Kind::Intent,
                title: r.meta.title.clone(),
                body,
                links: r.meta.links.clone(),
                supersedes: vec![r.meta.id.clone()],
                paths: r.meta.paths.clone(),
                tags,
                subject: r.meta.subject.clone(),
                source: r.meta.source.clone(),
                tracker: Some(r.meta.tracker.clone()),
                ..Default::default()
            },
        )?;
        out.push(Move {
            from_id: r.meta.id.clone(),
            id: w.id,
            from: from.clone(),
            to: to.clone(),
            event: event.clone(),
            at: at.to_string(),
            path: w.path,
        });
    }
    Ok(())
}

/// Moves for the events of commits since the last `sync` that moved, up to
/// HEAD: commits ktb did not make (by hand, a teammate's). Written to the
/// tree and left for the person or the next task commit. A first run only
/// marks HEAD.
pub fn sync(repo: &Repo) -> Result<Vec<Move>> {
    let statuses = Statuses::load(&repo.root);
    if !any(&statuses) {
        return Ok(Vec::new());
    }
    let root = &repo.root;
    let Some(head) = git(root, &["rev-parse", "HEAD"]).map(|h| h.trim().to_string()) else {
        return Ok(Vec::new());
    };
    let mark_path = root.join(MARK);
    let mark = std::fs::read_to_string(&mark_path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let set_mark = || {
        if let Some(p) = mark_path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(&mark_path, format!("{head}\n"));
    };
    if mark == head {
        return Ok(Vec::new());
    }
    // A first run, or a mark git no longer knows: start from HEAD.
    let base = (!mark.is_empty())
        .then(|| git(root, &["merge-base", &mark, &head]))
        .flatten()
        .map(|b| b.trim().to_string());
    let Some(base) = base else {
        set_mark();
        return Ok(Vec::new());
    };
    let (records, _) = repo.load(&Kind::ALL)?;
    // When each live intent's record came in: one in this window entered
    // its status at that commit, so only later events move it.
    let range = format!("{base}..{head}");
    let mut entered: HashMap<String, String> = HashMap::new();
    if let Some(log) = git(
        root,
        &[
            "log",
            "--no-renames",
            "--diff-filter=A",
            "--format=%x01%H",
            "--name-only",
            &range,
            "--",
            ".ktesio/intents",
        ],
    ) {
        let mut at = String::new();
        for l in log.lines() {
            if let Some(c) = l.strip_prefix('\u{1}') {
                at = c.to_string();
            } else if !l.is_empty() {
                // Newest first: the first commit seen is the latest add.
                entered.entry(l.to_string()).or_insert_with(|| at.clone());
            }
        }
    }
    let tracked: HashSet<String> = git(root, &["ls-files", "-z", "--", ".ktesio/intents"])
        .unwrap_or_default()
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let committed_now = git(
        root,
        &["diff", "--name-only", "-z", "HEAD", "--", ".ktesio/intents"],
    )
    .unwrap_or_default();
    let changed: HashSet<&str> = committed_now
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect();
    let mut seen = Seen {
        before: facts(root, &records, View::Rev(&base)),
        after: facts(root, &records, View::Rev(&head)),
        ..Default::default()
    };
    let mut by_rev: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in records.iter().filter(|r| r.meta.kind == Kind::Intent) {
        if !tracked.contains(&r.path) || changed.contains(r.path.as_str()) {
            // Not in HEAD as it is: it entered its status after HEAD.
            seen.skip.insert(r.meta.id.clone());
        } else if let Some(c) = entered.get(&r.path) {
            by_rev.entry(c.clone()).or_default().push(r.meta.id.clone());
        }
    }
    for (rev, ids) in by_rev {
        let f = facts(root, &records, View::Rev(&rev));
        for id in ids {
            seen.own_before
                .insert(id.clone(), f.get(&id).copied().unwrap_or_default());
        }
    }
    let due = due(&statuses, &records, &seen);
    let short = &head[..head.len().min(7)];
    let moved = write(repo, &due, short)?;
    set_mark();
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::parse;

    fn status(name: &str, on: &[(&str, &str)]) -> crate::status::Status {
        crate::status::Status {
            name: name.into(),
            label: String::new(),
            description: String::new(),
            aliases: Vec::new(),
            done: false,
            active: false,
            next: true,
            on: on
                .iter()
                .map(|(e, t)| (e.to_string(), t.to_string()))
                .collect(),
        }
    }

    fn table(on: &[(&str, &str)]) -> Statuses {
        Statuses {
            list: vec![
                status("work", on),
                status("review", &[]),
                status("other", &[]),
            ],
            custom: true,
        }
    }

    fn intent(id: &str, tag: &str) -> Record {
        let text = format!(
            "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"T\"\ntags = [\"{tag}\"]\n+++\nBody\nStatus: work\n"
        );
        let (meta, body) = parse(&text).unwrap();
        Record {
            meta,
            body,
            path: format!(".ktesio/intents/{id}.md"),
        }
    }

    fn facts(built: bool, cited: bool) -> Facts {
        Facts {
            built,
            cited,
            ..Default::default()
        }
    }

    fn seen(b: Facts, a: Facts) -> Seen<'static> {
        Seen {
            before: HashMap::from([("int-aaaaaa".to_string(), b)]),
            after: HashMap::from([("int-aaaaaa".to_string(), a)]),
            ..Default::default()
        }
    }

    #[test]
    fn moved_lines() {
        assert_eq!(
            moved_line("Moved: in-progress -> review on built (abc1234)"),
            Some(("in-progress", "review", "built", "abc1234"))
        );
        assert_eq!(
            moved_line("Moved: a -> b on planned"),
            Some(("a", "b", "planned", ""))
        );
        assert!(moved_line("Moved: the code to src/").is_none());
        assert!(moved_line("Moved: a -> b on lunch").is_none());
        assert_eq!(strip_moved("x\nMoved: a -> b on built\ny\n"), "x\ny\n");
    }

    #[test]
    fn moved_of_needs_mark_and_line() {
        let mut r = intent("int-aaaaaa", "status-review");
        r.body
            .push_str("\nMoved: work -> review on built (abc1234)\n");
        assert!(moved_of(&r).is_none());
        r.meta.tags.push(MOVED_BY_KTB.into());
        assert_eq!(
            moved_of(&r),
            Some(("work".into(), "built".into(), "abc1234".into()))
        );
    }

    #[test]
    fn same_body_but_moved_line() {
        assert!(crate::record::same_but_status(
            "A\nStatus: work\n",
            "A\nStatus: review\nMoved: work -> review on built (abc)\n"
        ));
        assert!(!crate::record::same_but_status(
            "A\nStatus: work\n",
            "B\nMoved: work -> review on built\n"
        ));
    }

    #[test]
    fn an_event_seen_moves_the_intent() {
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let d = due(&st, &recs, &seen(facts(false, false), facts(true, false)));
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].from.as_str(), d[0].to.as_str(), d[0].event.as_str()),
            ("work", "review", "built")
        );
    }

    #[test]
    fn edge_trigger_ignores_a_condition_true_on_entry() {
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let t = facts(true, true);
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
    }

    #[test]
    fn a_persons_move_back_is_not_undone() {
        // int-qn0s8w#ac6: built and cited long ago, the person put it back
        // in `work`: later runs see no change, so nothing moves.
        let st = table(&[("built", "review"), ("checks-cited", "other")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let t = facts(true, true);
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
    }

    #[test]
    fn the_first_event_in_table_order_wins() {
        let both = facts(true, true);
        let none = Facts::default();
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let st = table(&[("checks-cited", "other"), ("built", "review")]);
        let d = due(&st, &recs, &seen(none, both));
        assert_eq!(
            (d.len(), d[0].event.as_str(), d[0].to.as_str()),
            (1, "checks-cited", "other")
        );
        let st = table(&[("built", "review"), ("checks-cited", "other")]);
        let d = due(&st, &recs, &seen(none, both));
        assert_eq!(
            (d.len(), d[0].event.as_str(), d[0].to.as_str()),
            (1, "built", "review")
        );
    }

    #[test]
    fn moves_never_chain() {
        // `review` has a move on `built` too, but one run moves once.
        let mut st = table(&[("built", "review")]);
        st.list[1].on = vec![("built".into(), "other".into())];
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].to, "review");
    }

    #[test]
    fn local_events_and_the_only_filter() {
        let st = table(&[("planned", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let mut s = Seen::default();
        s.local.push(("int-aaaaaa".into(), "planned"));
        assert_eq!(due(&st, &recs, &s).len(), 1);
        let only = ["deps-done"];
        s.only = Some(&only);
        assert!(due(&st, &recs, &s).is_empty());
    }

    #[test]
    fn written_move_is_a_marked_restatement() {
        let dir = std::env::temp_dir().join(format!("ktb-moves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".ktesio/intents")).unwrap();
        let repo = Repo::new(&dir);
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        std::fs::write(
            dir.join(&recs[0].path),
            crate::record::render(&recs[0].meta, &recs[0].body),
        )
        .unwrap();
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        let m = write(&repo, &d, "abc1234").unwrap();
        assert_eq!(m.len(), 1);
        let text = std::fs::read_to_string(dir.join(&m[0].path)).unwrap();
        let (meta, body) = parse(&text).unwrap();
        assert!(meta.tags.contains(&"status-review".to_string()));
        assert!(!meta.tags.contains(&"status-work".to_string()));
        assert!(meta.tags.contains(&MOVED_BY_KTB.to_string()));
        assert_eq!(meta.supersedes, vec!["int-aaaaaa".to_string()]);
        assert!(body.contains("Status: review"));
        assert_eq!(
            body.lines().last(),
            Some("Moved: work -> review on built (abc1234)")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
