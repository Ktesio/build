//! The one screen a person reads after a run, and the two answers it asks
//! for: accept an assumption (it becomes a decision) or reject it (a
//! decision records why, and the commits built on it are listed or reverted).

use std::collections::HashMap;
use std::time::Instant;

use ktesio_model::{Config, Error, Kind, Meta, Record, Repo, Result, Trackers, git_history};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::check::{CheckArgs, Finding, active, check, leashes};
use crate::digest_text::{Start, render};
use crate::revert::{refuse_unsafe, require_clean, revert_keep_records};
use crate::{now, st};

const DIGEST_KEY: &str = "digest_at";
const WEEK: i64 = 7 * 86_400;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DigestArgs {
    /// Unix seconds or `YYYY-MM-DD`; default: the last digest, or a week.
    #[serde(default)]
    pub since: Option<String>,
    /// Show without moving the "last digest" mark.
    #[serde(default)]
    pub peek: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Built {
    pub sha: String,
    pub subject: String,
    pub task: String,
    pub assumptions: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Waiting {
    pub id: String,
    pub title: String,
    pub confidence: f64,
    pub used: i64,
    pub leash: i64,
    pub commits: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Learn {
    pub kind: String,
    pub tier: String,
    pub failure: String,
    pub times: i64,
    pub tasks: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TierCost {
    pub tier: String,
    pub tasks: i64,
    pub first_try: i64,
    pub tokens: i64,
    /// Tasks whose host reported no count, so `tokens` holds the tier's
    /// estimate for them.
    pub estimated_tasks: i64,
    /// The part of `tokens` that is estimates.
    pub estimated_tokens: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct StatusMove {
    /// The record that holds the new status.
    pub intent: String,
    pub title: String,
    pub from: String,
    pub to: String,
    /// The event of a ktb move, or `--state`.
    pub event: String,
    pub commit: String,
    /// `ktb` or `person`.
    pub by: &'static str,
}

/// Intent records committed since `since` that changed an intent's status.
fn status_moves(
    repo: &Repo,
    records: &[ktesio_model::Record],
    since: i64,
) -> Result<Vec<StatusMove>> {
    let mut args = vec!["log".to_string(), "--no-show-signature".to_string()];
    args.extend(since_arg(since));
    args.extend(
        [
            "--no-renames",
            "--diff-filter=A",
            "--format=%x01%h",
            "--name-only",
            "--",
            ".ktesio/intents",
        ]
        .map(String::from),
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let log = git_history(&repo.root, &args)?;
    let word = |r: &ktesio_model::Record| {
        r.meta
            .tags
            .iter()
            .find_map(|t| t.strip_prefix("status-"))
            .map(str::to_string)
    };
    // Intents by path and by id, once: the log names one path per line.
    let mut by_path: HashMap<&str, &ktesio_model::Record> = HashMap::new();
    let mut by_id: HashMap<&str, &ktesio_model::Record> = HashMap::new();
    for r in records.iter().filter(|r| r.meta.kind == Kind::Intent) {
        by_path.entry(r.path.as_str()).or_insert(r);
        by_id.entry(r.meta.id.as_str()).or_insert(r);
    }
    let mut out = Vec::new();
    let mut at = "";
    for l in log.lines() {
        if let Some(c) = l.strip_prefix('\u{1}') {
            at = c;
            continue;
        }
        let Some(&r) = by_path.get(l) else {
            continue;
        };
        let Some(&old) = r.meta.supersedes.iter().find_map(|s| by_id.get(s.as_str())) else {
            continue;
        };
        let (Some(from), Some(to)) = (word(old), word(r)) else {
            continue;
        };
        if from == to {
            continue;
        }
        let (by, event) = match ktesio_model::moved_of(r) {
            Some((_, e, _)) => ("ktb", e),
            None => ("person", "--state".to_string()),
        };
        out.push(StatusMove {
            intent: r.meta.id.clone(),
            title: r.meta.title.clone(),
            from,
            to,
            event,
            commit: at.to_string(),
            by,
        });
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DigestOut {
    pub since: i64,
    pub built: Vec<Built>,
    pub waiting: Vec<Waiting>,
    pub drift: Vec<String>,
    pub questions: Vec<(String, String)>,
    pub cost: Vec<TierCost>,
    /// Planning tokens over all tokens.
    pub planning_share: f64,
    /// Tokens spent on work later rolled back, over all tokens.
    pub wasted_share: f64,
    /// True when any token count is an estimate.
    pub estimated: bool,
    /// Failures worth a lesson or a control: tasks that needed a retry, an
    /// escalation or stopped, grouped by kind, tier and what failed.
    pub learn: Vec<Learn>,
    /// The repo's `[[status]]` statuses with their counts; none without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statuses: Option<ktesio_model::StatusTable>,
    /// Status changes committed since `since`, newest first: ktb's moves
    /// and a person's `--state`. Only with `[[status]]`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<StatusMove>,
    /// Why drift comes from the index as last synced, or this digest is not
    /// remembered as the last one: the cache can't be written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    /// What the sync before it could not do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub text: String,
    pub ms: u64,
}

fn parse_since(s: &str) -> Result<i64> {
    if let Ok(n) = s.parse::<i64>() {
        return Ok(n);
    }
    let p: Vec<i64> = s.split('-').filter_map(|x| x.parse().ok()).collect();
    if p.len() != 3 {
        return Err(Error::usage(format!(
            "since: {s:?} is not unix seconds or YYYY-MM-DD"
        )));
    }
    // Days from civil (Howard Hinnant).
    let (y, m, d) = (if p[1] <= 2 { p[0] - 1 } else { p[0] }, p[1], p[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok((era * 146_097 + doe - 719_468) * 86_400)
}

/// git's `--since` for unix seconds, or `None` for all history. A bare
/// `@N` is read as a timestamp only when N has more than eight digits, so
/// the zone goes with it: `@N +0000` is git's raw date format at any length.
fn since_arg(since: i64) -> Option<String> {
    (since > 0).then(|| format!("--since=@{since} +0000"))
}

/// Index tracker references once per walk, including superseded intents.
struct Footers<'a> {
    trackers: &'a Trackers,
    intents: HashMap<&'a str, &'a Record>,
}

impl<'a> Footers<'a> {
    fn new(trackers: &'a Trackers, records: &'a [Record]) -> Self {
        let mut intents = HashMap::new();
        if trackers.trailers && trackers.trailer == "{ref}" {
            intents.extend(
                records
                    .iter()
                    .filter(|r| r.meta.kind == Kind::Intent && !r.meta.tracker.is_empty())
                    .map(|r| (r.meta.id.as_str(), r)),
            );
        }
        Self { trackers, intents }
    }
}

/// Read NUL-separated sha, subject and full message fields. The grep in
/// each history walk only selects candidates, never evidence.
fn parse_log<'a>(log: &'a str, footers: &'a Footers) -> impl Iterator<Item = Built> + 'a {
    let mut fields = log.split_terminator('\0');
    std::iter::from_fn(move || {
        // Skip any signature output before the sha on older git versions.
        let sha = fields.next()?.trim().lines().last().unwrap_or("").trim();
        let subject = fields.next()?;
        let msg = fields.next()?;
        let mut row = Built {
            sha: sha.to_string(),
            subject: subject.to_string(),
            ..Default::default()
        };
        for (key, value) in footers.trackers.build_trailers(msg, &footers.intents) {
            match key {
                "Ktesio-Task" if row.task.is_empty() => row.task = value.to_string(),
                "Ktesio-Assumption" => row.assumptions.push(value.to_string()),
                _ => {}
            }
        }
        Some(row)
    })
    .filter(|row| !row.sha.is_empty())
}

/// Commits since `since` that carry a valid task trailer.
fn built(repo: &Repo, footers: &Footers, since: i64) -> Result<Vec<Built>> {
    let since = since_arg(since);
    let mut args = vec![
        "log",
        "--no-show-signature",
        "-F",
        "--grep=Ktesio-Task:",
        "-z",
        "--format=%h%x00%s%x00%B",
    ];
    args.extend(since.as_deref());
    let log = git_history(&repo.root, &args)?;
    Ok(parse_log(&log, footers)
        .filter(|row| !row.task.is_empty())
        .collect())
}

/// One walk for all open assumptions, or for the one being settled.
/// A repeated trailer counts once per commit in either case.
fn assumption_commits(repo: &Repo, footers: &Footers, grep: &str) -> Result<Vec<Built>> {
    let grep = format!("--grep={grep}");
    let log = git_history(
        &repo.root,
        &[
            "log",
            "--no-show-signature",
            "-F",
            &grep,
            "-z",
            "--format=%H%x00%s%x00%B",
        ],
    )?;
    Ok(parse_log(&log, footers)
        .filter(|row| !row.assumptions.is_empty())
        .collect())
}

/// Commits built on an assumption, newest first: (sha, subject). A commit
/// counts when one of its `Ktesio-Assumption:` trailers is exactly `asm`,
/// however the trailer is spaced. Git preselects on the bare id, which
/// every such commit holds, so this keeps the commits `rollback_counts`
/// counts for `asm`.
pub fn rollback_list(repo: &Repo, asm: &str) -> Result<Vec<(String, String)>> {
    let cfg = Config::load(&repo.root).unwrap_or_default();
    let records = if cfg.trackers.trailers && cfg.trackers.trailer == "{ref}" {
        repo.load(&[Kind::Intent])?.0
    } else {
        Vec::new()
    };
    let footers = Footers::new(&cfg.trackers, &records);
    Ok(rollback_filter(
        assumption_commits(repo, &footers, asm)?,
        asm,
    ))
}

fn rollback_filter(commits: Vec<Built>, asm: &str) -> Vec<(String, String)> {
    commits
        .into_iter()
        .filter(|c| c.assumptions.iter().any(|a| a == asm))
        .map(|c| (c.sha, c.subject))
        .collect()
}

/// How many commits each assumption has built on it, by the same rule as
/// `rollback_list`, from one walk of history rather than one per assumption.
fn rollback_counts(repo: &Repo, footers: &Footers) -> Result<HashMap<String, usize>> {
    let mut n = HashMap::new();
    for mut row in assumption_commits(repo, footers, "Ktesio-Assumption:")? {
        row.assumptions.sort_unstable();
        row.assumptions.dedup();
        for a in row.assumptions {
            *n.entry(a).or_insert(0) += 1;
        }
    }
    Ok(n)
}

pub fn digest(repo: &Repo, cfg: &Config, store: &mut Store, a: DigestArgs) -> Result<DigestOut> {
    let t0 = Instant::now();
    let (since, start) = match &a.since {
        Some(s) => (parse_since(s)?, Start::Flag),
        None => match store.meta(DIGEST_KEY)?.and_then(|v| v.parse().ok()) {
            Some(mark) => (mark, Start::Mark),
            None => (now() - WEEK, Start::Week),
        },
    };
    let (records, _) = repo.load(&Kind::ALL)?;
    let footers = Footers::new(&cfg.trackers, &records);
    let mut out = DigestOut {
        since,
        built: built(repo, &footers, since)?,
        ..Default::default()
    };
    let drift = check(
        repo,
        cfg,
        store,
        CheckArgs {
            scope: "touched".into(),
        },
    )?;
    (out.stale, out.warning) = (drift.stale, drift.warning);
    // A spent leash shows with the assumptions to settle.
    let drift: Vec<Finding> = drift
        .findings
        .into_iter()
        .filter(|f| f.kind != "leash")
        .collect();
    out.drift = drift.iter().map(|f| f.msg.clone()).collect();
    out.statuses = ktesio_model::status_table(&repo.root, &records);
    if out.statuses.is_some() {
        out.moves = status_moves(repo, &records, since)?;
    }
    let act = active(&records);
    let waiting = leashes(store, &act)?;
    let counts = if waiting.is_empty() {
        HashMap::new()
    } else {
        rollback_counts(repo, &footers)?
    };
    for (id, used, leash) in waiting {
        let r = act.iter().find(|r| r.meta.id == id).expect("active");
        out.waiting.push(Waiting {
            commits: counts.get(&id).copied().unwrap_or(0),
            title: r.meta.title.clone(),
            confidence: r.meta.confidence.unwrap_or(0.0),
            id,
            used,
            leash,
        });
    }
    out.waiting.sort_by(|a, b| {
        (b.used * 100 / b.leash.max(1))
            .cmp(&(a.used * 100 / a.leash.max(1)))
            .then(a.id.cmp(&b.id))
    });
    out.questions = act
        .iter()
        .filter(|r| r.meta.kind == Kind::Question)
        .map(|r| (r.meta.id.clone(), r.meta.title.clone()))
        .collect();
    {
        let mut q = store
            .conn
            .prepare_cached(
                "SELECT tier, count(*), sum(first_try), sum(tokens), sum(estimated),
                        sum(CASE WHEN estimated THEN tokens ELSE 0 END)
                 FROM outcomes WHERE at>=?1 GROUP BY tier",
            )
            .map_err(st)?;
        let rows = q
            .query_map([since], |r| {
                Ok(TierCost {
                    tier: r.get(0)?,
                    tasks: r.get(1)?,
                    first_try: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    tokens: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    estimated_tasks: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    estimated_tokens: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                })
            })
            .map_err(st)?;
        for row in rows {
            let c = row.map_err(st)?;
            out.estimated |= c.estimated_tasks > 0;
            out.cost.push(c);
        }
        out.cost.sort_by_key(|c| ktesio_guard::rank(&c.tier));
    }
    let task_tokens: i64 = out.cost.iter().map(|c| c.tokens).sum();
    let planning: i64 = store
        .conn
        .query_row(
            "SELECT coalesce(sum(planning_tokens), 0) FROM slices WHERE at>=?1",
            [since],
            |r| r.get(0),
        )
        .map_err(st)?;
    let wasted: i64 = store
        .conn
        .query_row(
            "SELECT coalesce(sum(tokens), 0) FROM outcomes WHERE at>=?1 AND wasted=1",
            [since],
            |r| r.get(0),
        )
        .map_err(st)?;
    let total = (task_tokens + planning).max(1) as f64;
    out.planning_share = planning as f64 / total;
    out.wasted_share = wasted as f64 / total;
    {
        let mut q = store
            .conn
            .prepare_cached(
                "SELECT kind, tier, note, count(*), group_concat(DISTINCT task) FROM outcomes
                 WHERE at>=?1 AND pass=0 AND note!='' AND note NOT LIKE 'paused:%'
                 GROUP BY kind, tier, note ORDER BY count(*) DESC LIMIT 5",
            )
            .map_err(st)?;
        let rows = q
            .query_map([since], |r| {
                Ok(Learn {
                    kind: r.get(0)?,
                    tier: r.get(1)?,
                    failure: r.get(2)?,
                    times: r.get(3)?,
                    tasks: r
                        .get::<_, String>(4)?
                        .split(',')
                        .map(str::to_string)
                        .collect(),
                })
            })
            .map_err(st)?;
        for row in rows {
            out.learn.push(row.map_err(st)?);
        }
    }
    if !a.peek && store.unwritable.is_none() && out.stale.is_none() {
        match store.set_meta(DIGEST_KEY, &now().to_string()) {
            Err(e) if e.is_unwritable() => {
                out.stale
                    .get_or_insert(format!("{e}. The next digest starts where this one did"));
            }
            r => r?,
        }
    }
    out.text = render(&out, &drift, start);
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SettleOut {
    /// The decision written.
    pub id: String,
    pub path: String,
    /// Commits built on the assumption, newest first.
    pub commits: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reverted: bool,
}

/// Write the decision that settles assumption `asm`. Accepted (`held`),
/// it keeps the assumption's paths and text, as a decision about how the
/// code is. Rejected, it says so and quotes the assumption as ruled out,
/// and records history with no paths, so no change makes it `stale`.
fn settle(
    repo: &Repo,
    asm: &str,
    title: String,
    note: &str,
    held: bool,
) -> Result<(ktesio_model::Record, ktesio_model::Record)> {
    let Some(r) = repo.get(asm)? else {
        return Err(Error::usage(format!("unknown assumption {asm}")));
    };
    if r.meta.kind != Kind::Assumption {
        return Err(Error::usage(format!("{asm} is not an assumption")));
    }
    // The decision an accepted one becomes copies it.
    if held {
        repo.refuse_rewrite(&[asm.to_string()])?;
    }
    let (records, _) = repo.load(&Kind::ALL)?;
    if let Some(by) = records
        .iter()
        .find(|x| x.meta.supersedes.iter().any(|s| s == asm))
    {
        return Err(Error::usage(format!(
            "{asm} is already settled by {}",
            by.meta.id
        )));
    }
    let body = if held {
        if note.trim().is_empty() {
            r.body.clone()
        } else {
            format!("{}\n\n{}", note.trim(), r.body)
        }
    } else {
        rejected_body(asm, &r.meta.title, note, &r.body)
    };
    let meta = Meta {
        id: String::new(),
        kind: Kind::Decision,
        title,
        created: String::new(),
        links: r.meta.links.clone(),
        supersedes: vec![asm.to_string()],
        paths: if held {
            r.meta.paths.clone()
        } else {
            Vec::new()
        },
        tags: r.meta.tags.clone(),
        subject: r.meta.subject.clone(),
        source: String::new(),
        tracker: r.meta.tracker.clone(),
        check: String::new(),
        severity: String::new(),
        confidence: None,
        leash: None,
    };
    let d = repo.create(meta, &body)?;
    Ok((r, d))
}

/// The body of a "Rejected:" decision: the assumption by id and that it
/// does not hold, the note as what holds instead, then the assumption's
/// text quoted under a line that rules it out. Never the text alone, which
/// a reader would take as holding (#264).
fn rejected_body(asm: &str, title: &str, note: &str, was: &str) -> String {
    let mut b = format!("Rejected {asm}: \"{}\" does not hold.\n", title.trim());
    if !note.trim().is_empty() {
        b.push_str(&format!("\nInstead: {}\n", note.trim()));
    }
    if !was.trim().is_empty() {
        b.push_str("\nWhat it assumed, now ruled out:\n\n");
        for l in was.trim().lines() {
            let q = if l.trim().is_empty() {
                ">\n".to_string()
            } else {
                format!("> {}\n", l.trim_end())
            };
            // The quote's two bytes a line must not push a long body past
            // the record cap: the rest is cut, the assumption keeps it.
            if b.len() + q.len() + "> …\n".len() > QUOTE_ROOM {
                b.push_str("> …\n");
                break;
            }
            b.push_str(&q);
        }
    }
    b
}

/// Room for a rejection's body, under the record body cap (8 KiB).
const QUOTE_ROOM: usize = 8000;

/// The assumption holds: it becomes a decision that supersedes it.
pub fn accept(repo: &Repo, asm: &str, note: &str) -> Result<SettleOut> {
    let r = repo.get(asm)?.map(|r| r.meta.title).unwrap_or_default();
    // Read first, so a git that fails leaves the assumption unsettled.
    let commits = rollback_list(repo, asm)?;
    let (_, d) = settle(repo, asm, r, note, true)?;
    Ok(SettleOut {
        id: d.meta.id,
        path: d.path,
        commits: commits.into_iter().map(|c| c.0).collect(),
        reverted: false,
    })
}

/// The assumption was wrong: a "Rejected:" decision with no paths records
/// why (#227), the commits built on it are listed (or reverted, newest first), and their
/// outcomes count as wasted.
pub fn reject(
    repo: &Repo,
    store: &mut Store,
    asm: &str,
    note: &str,
    revert: bool,
) -> Result<SettleOut> {
    if revert && ktesio_model::managed(repo)? {
        return Err(Error::usage("revert needs explicit controlled execution"));
    }
    let title = repo
        .get(asm)?
        .map(|r| format!("Rejected: {}", r.meta.title))
        .unwrap_or_default();
    let commits: Vec<String> = rollback_list(repo, asm)?.into_iter().map(|c| c.0).collect();
    if revert && !commits.is_empty() {
        require_clean(&repo.root)?;
        refuse_unsafe(&repo.root, &commits)?;
    }
    let (_, d) = settle(repo, asm, title, note, false)?;
    {
        let mut q = store
            .conn
            .prepare_cached("UPDATE outcomes SET wasted=1 WHERE sha=?1")
            .map_err(st)?;
        for c in &commits {
            q.execute(params![c]).map_err(st)?;
        }
    }
    let mut reverted = false;
    if revert && !commits.is_empty() {
        // Revert the code, keep the records: memory of what was tried and
        // why it was rejected must survive the rollback.
        let short: Vec<&str> = commits.iter().map(|c| &c[..c.len().min(12)]).collect();
        let msg = format!(
            "Revert work built on rejected assumption {asm}\n\nReverts {}.\n\nKtesio-Rejected: {asm}\nKtesio-Decision: {}\nKtesio-Reverted: {}\n",
            short.join(", "),
            d.meta.id,
            short.join(", ")
        );
        // The decision just written goes into the revert's commit; no other
        // `.ktesio/` file does.
        revert_keep_records(&repo.root, &commits, &msg, &[d.path.as_str()]).map_err(|f| {
            Error::env(format!(
                "{}; decision {} is written; {}; revert by hand: git revert {}",
                f.say(),
                d.meta.id,
                f.left(),
                commits.join(" ")
            ))
        })?;
        reverted = true;
    }
    Ok(SettleOut {
        id: d.meta.id,
        path: d.path,
        commits,
        reverted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_since("2026-11-26").unwrap(), 1_795_651_200);
        assert_eq!(parse_since("1970-01-01").unwrap(), 0);
        assert_eq!(parse_since("123").unwrap(), 123);
        assert!(parse_since("soon").is_err());
        assert_eq!(since_arg(0), None);
        assert_eq!(since_arg(-86_400), None);
        assert_eq!(since_arg(100).unwrap(), "--since=@100 +0000");
    }

    /// int-x3qw0x#ac2, int-x3qw0x#ac3, int-x3qw0x#ac5: blank lines, record syntax and
    /// `acN` lines stay inside the quote, the file parses back, and a body
    /// near the record cap is cut rather than refused.
    #[test]
    fn rejected_body_quotes_every_line() {
        let was = "Use the \"x\" flag\n\n+++\nac1: rows\n  indented\n```\ncode";
        let b = rejected_body("asm-aaaaaa", "Use \"x\"", "", was);
        assert!(
            b.starts_with("Rejected asm-aaaaaa: \"Use \"x\"\" does not hold.\n"),
            "{b}"
        );
        assert!(!b.contains("Instead:"));
        let quoted: Vec<&str> = b.lines().skip_while(|l| !l.starts_with('>')).collect();
        assert_eq!(
            quoted,
            [
                "> Use the \"x\" flag",
                ">",
                "> +++",
                "> ac1: rows",
                ">   indented",
                "> ```",
                "> code"
            ]
        );
        let text = format!(
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"t\"\ncreated = \"2026-12-11\"\n+++\n\n{b}"
        );
        let (_, body) = ktesio_model::parse(&text).unwrap();
        assert_eq!(body.trim(), b.trim());
        assert_eq!(
            rejected_body("asm-aaaaaa", "T", "", "  "),
            "Rejected asm-aaaaaa: \"T\" does not hold.\n"
        );
        let long = "word ".repeat(30).trim().to_string() + "\n";
        let big = rejected_body("asm-aaaaaa", "T", "why", &long.repeat(60));
        assert!(
            big.len() <= QUOTE_ROOM && big.ends_with("> …\n"),
            "{}",
            big.len()
        );
    }

    #[test]
    fn trailers() {
        let msg = "x\n\nKtesio-Task: tsk-111111\nKtesio-Assumption: asm-aaaaaa\nKtesio-Assumption: asm-bbbbbb\n";
        assert_eq!(
            Trackers::default().build_trailers(msg, &HashMap::new()),
            [
                ("Ktesio-Task", "tsk-111111"),
                ("Ktesio-Assumption", "asm-aaaaaa"),
                ("Ktesio-Assumption", "asm-bbbbbb"),
            ]
        );
    }

    /// gpg lines before a sha (`log.showSignature`) are skipped, and a
    /// trailer with no space or two spaces after the colon names its id
    /// for both the count and the list.
    #[test]
    fn assumption_log_records() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let c = "c".repeat(40);
        let log = format!(
            "gpg: Signature made Sun Dec 13\ngpg: Good signature\n{a}\0one\0one\n\nKtesio-Assumption:asm-xxxxxx\n\0\
             {b}\0two\0two\n\nKtesio-Assumption:  asm-xxxxxx\nKtesio-Assumption: asm-xxxxxx\n\0\
             {c}\0three\0see asm-xxxxxx\n\nKtesio-Assumption: asm-xxxxxy\n\0"
        );
        let commits: Vec<_> = parse_log(&log, &Footers::new(&Trackers::default(), &[])).collect();
        assert_eq!(commits.len(), 3);
        assert_eq!(commits[0].sha, a);
        assert_eq!(commits[0].assumptions, ["asm-xxxxxx"]);
        assert_eq!(commits[1].assumptions, ["asm-xxxxxx", "asm-xxxxxx"]);
        let list = rollback_filter(commits, "asm-xxxxxx");
        assert_eq!(list, [(a, "one".to_string()), (b, "two".to_string())]);
    }
}
