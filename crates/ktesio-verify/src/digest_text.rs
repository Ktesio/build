//! The digest's `text`: Markdown that also reads in a terminal. Each section
//! opens with a bold line holding its count and what it asks, then a table
//! whose columns are padded to one width. Suggested actions come last, each
//! worked out from the digest's own fields.

use crate::check::Finding;
use crate::digest::DigestOut;

/// Where the digest's start came from: `--since`, the last digest's mark,
/// or a week back when there is neither.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Start {
    Flag,
    Mark,
    Week,
}

// Rows shown per table before `… N more`.
const BUILT: usize = 10;
const WAITING: usize = 10;
const STALE: usize = 8;
const OTHER: usize = 5;
const QUESTIONS: usize = 5;
const ACTIONS: usize = 5;
/// Status changes shown.
const MOVES: usize = 10;
/// The longest commit subject shown, in characters.
const SUBJECT: usize = 72;
/// The longest record title or message shown: these tables have more columns.
const TITLE: usize = 56;
/// Shares of all tokens that get an action.
const ROLLED_BACK: f64 = 0.10;
const PLANNING: f64 = 0.50;

fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// `1234567` as `1,234,567`.
fn num(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut s = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            s.push(',');
        }
        s.push(c);
    }
    if n < 0 { format!("-{s}") } else { s }
}

/// An id, path or command as a code span.
fn code(s: &str) -> String {
    format!("`{}`", s.replace('|', "\\|"))
}

/// What Markdown would read as markup, escaped: `|` ends a table cell
/// anywhere; `*` and a `<` that opens a tag only outside a code span.
fn escape(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut in_code = false;
    for (i, &ch) in c.iter().enumerate() {
        let tag = || {
            c.get(i + 1)
                .is_some_and(|n| n.is_alphabetic() || "/!?".contains(*n))
        };
        match ch {
            '`' => in_code = !in_code,
            '|' => out.push('\\'),
            '*' if !in_code => out.push('\\'),
            '<' if !in_code && tag() => out.push('\\'),
            _ => {}
        }
        out.push(ch);
    }
    out
}

/// The end of a Conventional Commits prefix (`fix(index)!: `), which is no
/// clause to cut at; 0 without one.
fn prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = b.iter().take_while(|x| x.is_ascii_lowercase()).count();
    if i == 0 || i > 12 {
        return 0;
    }
    if b.get(i) == Some(&b'(') {
        match b[i..].iter().position(|x| *x == b')') {
            Some(n) if n < 32 => i += n + 1,
            _ => return 0,
        }
    }
    if b.get(i) == Some(&b'!') {
        i += 1;
    }
    if b.get(i) == Some(&b':') && b.get(i + 1) == Some(&b' ') {
        i + 2
    } else {
        0
    }
}

/// One line for a table cell, about `max` characters at most: text that
/// fits is kept whole; longer text is cut as a commit subject is, on a
/// clause or a whole phrase (`word_cut`), and ends in `…`.
fn brief(s: &str, max: usize) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return escape(&line);
    }
    // The type stays; the cut is made on what it introduces.
    let p = Some(prefix(&line)).filter(|p| *p <= max / 2).unwrap_or(0);
    let room = max - 1 - p;
    let mut cut = format!("{}{}", &line[..p], crate::word_cut(&line[p..], room));
    // A code span the cut opened is closed again.
    if cut.matches('`').count() % 2 == 1 {
        cut.push('`');
    }
    escape(&cut) + "…"
}

/// A Markdown table with every column padded to its widest cell, so it
/// reads unrendered too. `right` holds the columns of numbers.
fn table(head: &[&str], right: &[usize], rows: &[Vec<String>]) -> String {
    let width: Vec<usize> = head
        .iter()
        .enumerate()
        .map(|(i, h)| {
            rows.iter()
                .map(|r| r[i].chars().count())
                .chain([h.chars().count(), 3])
                .max()
                .unwrap_or(3)
        })
        .collect();
    let line = |cells: &mut dyn Iterator<Item = &str>| {
        let cells: Vec<String> = cells
            .enumerate()
            .map(|(i, c)| {
                let w = width[i];
                if right.contains(&i) {
                    format!("{c:>w$}")
                } else {
                    format!("{c:<w$}")
                }
            })
            .collect();
        format!("| {} |\n", cells.join(" | "))
    };
    let rule: Vec<String> = width
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if right.contains(&i) {
                format!("{}:", "-".repeat(w - 1))
            } else {
                "-".repeat(*w)
            }
        })
        .collect();
    let mut s = line(&mut head.iter().copied());
    s.push_str(&line(&mut rule.iter().map(String::as_str)));
    for r in rows {
        s.push_str(&line(&mut r.iter().map(String::as_str)));
    }
    s
}

/// The line under a table that was cut short: how many more, and the
/// command that lists them.
fn more(hidden: usize, cmd: &str) -> String {
    if hidden == 0 {
        String::new()
    } else {
        format!("\n… {hidden} more: {}\n", code(cmd))
    }
}

fn built(d: &DigestOut, start: Start) -> String {
    let day = ktesio_model::date(d.since.max(0) as u64);
    let when = match start {
        Start::Flag if d.since <= 0 => "in all history".to_string(),
        Start::Flag => format!("since {day}"),
        Start::Mark => format!("since the last digest ({day})"),
        Start::Week => "in the last week".to_string(),
    };
    if d.built.is_empty() {
        return format!("**Built** · no commits {when}\n");
    }
    let rows: Vec<Vec<String>> = d
        .built
        .iter()
        .take(BUILT)
        .map(|b| vec![code(&b.sha), brief(&b.subject, SUBJECT)])
        .collect();
    let since = if d.since > 0 {
        format!(" --since='@{} +0000'", d.since)
    } else {
        String::new()
    };
    format!(
        "**Built** · {} {when}\n\n{}{}",
        count(d.built.len(), "commit"),
        table(&["Commit", "Subject"], &[], &rows),
        more(
            d.built.len().saturating_sub(BUILT),
            &format!("git log --oneline -F --grep=Ktesio-Task:{since}")
        )
    )
}

fn waiting(d: &DigestOut) -> Option<String> {
    let n = d.waiting.len();
    if n == 0 {
        return None;
    }
    let rows: Vec<Vec<String>> = d
        .waiting
        .iter()
        .take(WAITING)
        .map(|w| {
            vec![
                code(&w.id),
                brief(&w.title, TITLE),
                format!("{:.0}%", w.confidence * 100.0),
                format!("{}/{}", w.used, w.leash),
                w.commits.to_string(),
            ]
        })
        .collect();
    Some(format!(
        "**Assumptions** · {n} to settle: accept or reject {}\n\n{}{}",
        if n == 1 { "it" } else { "each" },
        table(
            &["Assumption", "Says", "Confidence", "Leash used", "Commits"],
            &[2, 3, 4],
            &rows
        ),
        more(n.saturating_sub(WAITING), "ktb recall --kind assumption")
    ))
}

/// The repo's statuses: how many active intents each holds and how many of
/// those the built rule finds built. Only for a repo with `[[status]]`.
fn statuses(d: &DigestOut) -> Option<String> {
    let t = d.statuses.as_ref()?;
    let mut rows: Vec<Vec<String>> = t
        .list
        .iter()
        .map(|c| {
            let s = &c.status;
            let label = if s.label.is_empty() || s.label == s.name {
                code(&s.name)
            } else {
                format!("{} ({})", code(&s.name), escape(&s.label))
            };
            let moved_in = d.moves.iter().filter(|m| m.to == s.name).count();
            vec![
                label,
                c.count.to_string(),
                c.built.to_string(),
                moved_in.to_string(),
            ]
        })
        .collect();
    for u in &t.undefined {
        rows.push(vec![
            format!("{} (undefined)", code(&format!("status-{}", u.word))),
            u.count.to_string(),
            String::new(),
            String::new(),
        ]);
    }
    if t.untagged > 0 {
        rows.push(vec![
            "untagged".into(),
            t.untagged.to_string(),
            String::new(),
            String::new(),
        ]);
    }
    let n: usize = t.list.iter().map(|c| c.count).sum();
    let map = if t.undefined.is_empty() {
        String::new()
    } else {
        format!(
            "; map the undefined tags: {}",
            code("ktb record intent --map-status")
        )
    };
    Some(format!(
        "**Statuses** · {} in {} {}{map}\n\n{}",
        count(n, "intent"),
        t.list.len(),
        if t.list.len() == 1 {
            "status"
        } else {
            "statuses"
        },
        table(
            &["Status", "Intents", "Built", "Moved in"],
            &[1, 2, 3],
            &rows
        )
    ))
}

/// Status changes since the digest start: ktb's moves and a person's.
fn moves(d: &DigestOut) -> Option<String> {
    let n = d.moves.len();
    if d.statuses.is_none() || n == 0 {
        return None;
    }
    let rows: Vec<Vec<String>> = d
        .moves
        .iter()
        .take(MOVES)
        .map(|m| {
            vec![
                format!("{} {}", code(&m.intent), brief(&m.title, TITLE)),
                format!("{} -> {}", code(&m.from), code(&m.to)),
                m.event.clone(),
                code(&m.commit),
                m.by.to_string(),
            ]
        })
        .collect();
    let ktb = d.moves.iter().filter(|m| m.by == "ktb").count();
    Some(format!(
        "**Moves** · {} since the start, {ktb} by ktb\n\n{}{}",
        count(n, "status change"),
        table(
            &["Intent", "From -> To", "Event", "Commit", "By"],
            &[],
            &rows
        ),
        more(n.saturating_sub(MOVES), "ktb digest --json (moves)")
    ))
}

/// Findings that ask whether records over a changed file still hold.
fn over_files(f: &Finding) -> bool {
    matches!(f.kind, "stale" | "ref-changed") && !f.files.is_empty() && !f.records.is_empty()
}

/// Records over changed files, as (files, records): one group per set of
/// files, so a file shows once for the records under it. Groups are in path
/// order and records in title order, ids being random.
type Groups<'a> = Vec<(&'a [String], Vec<&'a (String, String)>)>;

fn groups(drift: &[Finding]) -> Groups<'_> {
    let mut out: Groups = Vec::new();
    for f in drift.iter().filter(|f| over_files(f)) {
        let at = match out.iter().position(|g| g.0 == f.files.as_slice()) {
            Some(i) => i,
            None => {
                out.push((&f.files, Vec::new()));
                out.len() - 1
            }
        };
        for r in &f.records {
            if !out[at].1.iter().any(|x| x.0 == r.0) {
                out[at].1.push(r);
            }
        }
    }
    out.sort_by_key(|g| g.0);
    for g in &mut out {
        g.1.sort_by_key(|r| (&r.1, &r.0));
    }
    out
}

/// What an other finding says, without the id and title its row has.
fn says(f: &Finding) -> String {
    let mut m = f.msg.as_str();
    if let Some(rest) = m.strip_prefix(f.id.as_str()) {
        let rest = rest.trim_start_matches(':').trim_start();
        let titled = f
            .records
            .first()
            .and_then(|r| rest.strip_prefix(&format!("({}) ", r.1)));
        // `a, b and c all settle ...` names more than its row's record.
        if !rest.starts_with(',') {
            m = titled.unwrap_or(rest);
        }
    }
    brief(m, TITLE)
}

fn drifted(drift: &[Finding]) -> Option<String> {
    if drift.is_empty() {
        return None;
    }
    let groups = groups(drift);
    let records: usize = groups.iter().map(|g| g.1.len()).sum();
    let mut other: Vec<&Finding> = drift.iter().filter(|f| !over_files(f)).collect();
    other.sort_by_key(|f| f.severity != "error");
    let others = if records > 0 {
        count(other.len(), "other finding")
    } else {
        count(other.len(), "finding")
    };
    let mut s = match (records, other.len()) {
        (0, _) => format!("**Drift** · {others} to fix\n"),
        (1, 0) => "**Drift** · 1 record covers a file that changed. Is it still true?\n".into(),
        (n, 0) => {
            format!("**Drift** · {n} records cover files that changed. Are they still true?\n")
        }
        (1, _) => format!(
            "**Drift** · 1 record covers a file that changed, and {others}. Is the record still true?\n"
        ),
        (n, _) => format!(
            "**Drift** · {n} records cover files that changed, and {others}. Are the records still true?\n"
        ),
    };
    if records > 0 {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for (files, rs) in &groups {
            for (i, (id, title)) in rs.iter().map(|r| (&r.0, &r.1)).enumerate() {
                let file = match (i, files.len()) {
                    (0, 1) => code(&files[0]),
                    (0, n) => format!("{} +{} more", code(&files[0]), n - 1),
                    _ => String::new(),
                };
                rows.push(vec![file, code(id), brief(title, TITLE)]);
            }
        }
        rows.truncate(STALE);
        s.push('\n');
        s.push_str(&table(&["Changed file", "Record", "Says"], &[], &rows));
    }
    if !other.is_empty() {
        let rows: Vec<Vec<String>> = other
            .iter()
            .take(OTHER)
            .map(|f| vec![code(f.kind), code(&f.id), says(f)])
            .collect();
        s.push('\n');
        s.push_str(&table(&["Finding", "Record", "Says"], &[], &rows));
    }
    s.push_str(&more(
        records.saturating_sub(STALE) + other.len().saturating_sub(OTHER),
        "ktb check",
    ));
    Some(s)
}

fn questions(d: &DigestOut) -> Option<String> {
    let n = d.questions.len();
    if n == 0 {
        return None;
    }
    let rows: Vec<Vec<String>> = d
        .questions
        .iter()
        .take(QUESTIONS)
        .map(|(id, t)| vec![code(id), brief(t, SUBJECT)])
        .collect();
    Some(format!(
        "**Open questions** · {n} waiting for an answer\n\n{}{}",
        table(&["Question", "Asks"], &[], &rows),
        more(n.saturating_sub(QUESTIONS), "ktb recall --kind question")
    ))
}

fn learn(d: &DigestOut) -> Option<String> {
    if d.learn.is_empty() {
        return None;
    }
    let rows: Vec<Vec<String>> = d
        .learn
        .iter()
        .map(|l| {
            vec![
                escape(&l.kind),
                escape(&l.tier),
                l.times.to_string(),
                brief(&l.failure, TITLE),
            ]
        })
        .collect();
    Some(format!(
        "**To learn from** · {} worth a lesson or a control\n\n{}",
        count(
            d.learn.iter().map(|l| l.times).sum::<i64>() as usize,
            "failed attempt"
        ),
        table(&["Task kind", "Tier", "Times", "Failed with"], &[2], &rows)
    ))
}

fn cost(d: &DigestOut) -> Option<String> {
    if d.cost.is_empty() {
        return None;
    }
    let mut head = vec!["Tier", "Tasks", "First try", "Tokens"];
    if d.estimated {
        head.push("Estimated");
    }
    let rows: Vec<Vec<String>> = d
        .cost
        .iter()
        .map(|c| {
            let mut row = vec![
                escape(&c.tier),
                c.tasks.to_string(),
                c.first_try.to_string(),
                num(c.tokens),
            ];
            if d.estimated {
                row.push(match c.estimated_tasks {
                    0 => String::new(),
                    n if n == c.tasks => "all".into(),
                    n => format!(
                        "{} for {}",
                        num(c.estimated_tokens),
                        count(n as usize, "task")
                    ),
                });
            }
            row
        })
        .collect();
    let mut s = format!(
        "**Cost** · {} tokens in {}; planning {:.0}%, rolled back {:.0}%\n\n{}",
        num(d.cost.iter().map(|c| c.tokens).sum()),
        count(d.cost.iter().map(|c| c.tasks).sum::<i64>() as usize, "task"),
        d.planning_share * 100.0,
        d.wasted_share * 100.0,
        table(&head, &[1, 2, 3], &rows)
    );
    if d.estimated {
        s.push_str("\nEstimated: the tier's default figure, for tasks with no count reported.\n");
    }
    Some(s)
}

/// At most five next steps, the most pressing first, each a command or a
/// skill and the reason for it. Only what the digest holds gets one.
fn actions(d: &DigestOut, drift: &[Finding]) -> String {
    let mut a: Vec<String> = Vec::new();
    let spent: Vec<_> = d.waiting.iter().filter(|w| w.used >= w.leash).collect();
    if let Some(w) = spent.first() {
        let (first, others) = match spent.len() {
            1 => ("", "so tasks built on it pause".to_string()),
            n => (
                " first",
                format!(
                    "{} {} more, so tasks built on them pause",
                    if n == 2 { "as is" } else { "as are" },
                    n - 1
                ),
            ),
        };
        let revert = match w.commits {
            0 => String::new(),
            n => format!(" (`--revert` undoes its {})", count(n, "commit")),
        };
        a.push(format!(
            "Settle `{id}`{first}: its leash is spent ({}/{}), {others}. `ktb accept {id}` if it holds, `ktb reject {id} --note \"why\"` if not{revert}.",
            w.used,
            w.leash,
            id = w.id
        ));
    }
    if !drift.is_empty() {
        let records: usize = groups(drift).iter().map(|g| g.1.len()).sum();
        let other = drift.iter().filter(|f| !over_files(f)).count();
        let supersede = "`ktb record <kind> --title \"…\" --supersedes <id>`";
        a.push(match records {
            0 => format!(
                "Run the `ktb-check` skill: it fixes the {} that `ktb check` lists.",
                count(other, "finding")
            ),
            n => {
                let confirm = if drift.iter().any(|f| f.kind == "stale") {
                    format!(
                        "it confirms each one that still holds (`ktb check --confirm <id>`) and supersedes each that does not ({supersede})"
                    )
                } else {
                    format!("it supersedes each one that no longer holds ({supersede})")
                };
                let also = match other {
                    0 => String::new(),
                    m => format!(" It also fixes the {}.", count(m, "other finding")),
                };
                format!(
                    "Run the `ktb-check` skill on the {} over changed files: {confirm}.{also}",
                    count(n, "record")
                )
            }
        });
    }
    match d.questions.as_slice() {
        [] => {}
        [(id, _)] => a.push(format!(
            "Answer `{id}`: record the answer with `ktb record decision --title \"…\" --supersedes {id}`."
        )),
        q => a.push(format!(
            "Answer the {} open questions: record each answer with `ktb record decision --title \"…\" --supersedes <id>`.",
            q.len()
        )),
    }
    if !d.learn.is_empty() {
        a.push(
            "Run the `ktb-learn` skill: it turns the failed attempts into lessons or controls."
                .to_string(),
        );
    }
    if spent.is_empty() {
        match d.waiting.as_slice() {
            [] => {}
            [w] => a.push(format!(
                "Settle `{id}` when you know: `ktb accept {id}` if it holds, `ktb reject {id} --note \"why\"` if not.",
                id = w.id
            )),
            w => a.push(format!(
                "Settle the {} assumptions when you know, fullest leash first: `ktb accept <id>` where one holds, `ktb reject <id> --note \"why\"` where not.",
                w.len()
            )),
        }
    }
    if !d.cost.is_empty() && d.wasted_share >= ROLLED_BACK {
        a.push(format!(
            "Rolled-back work took {:.0}% of the tokens: settle assumptions sooner, or lower `[guard] leash` in `ktesio.toml` so fewer tasks build on one.",
            d.wasted_share * 100.0
        ));
    }
    if !d.cost.is_empty() && d.planning_share > PLANNING {
        a.push(format!(
            "Planning took {:.0}% of the tokens, more than the tasks: `ktb report` shows the cost per merged change.",
            d.planning_share * 100.0
        ));
    }
    if a.is_empty() {
        return "**Suggested actions** · nothing here needs you; `ktb status` says what to build next\n"
            .into();
    }
    let mut s = String::from("**Suggested actions**\n\n");
    for (i, x) in a.iter().take(ACTIONS).enumerate() {
        s.push_str(&format!("{}. {x}\n", i + 1));
    }
    s
}

/// `drift` is `check`'s findings without the leashes, which the
/// assumptions table shows.
pub(crate) fn render(d: &DigestOut, drift: &[Finding], start: Start) -> String {
    let mut parts: Vec<String> = [("stale", &d.stale), ("warning", &d.warning)]
        .into_iter()
        .filter_map(|(k, v)| Some(format!("> {k}: {}\n", v.as_ref()?)))
        .collect();
    parts.push(built(d, start));
    parts.extend(statuses(d));
    parts.extend(moves(d));
    parts.extend(waiting(d));
    parts.extend(drifted(drift));
    parts.extend(questions(d));
    parts.extend(learn(d));
    parts.extend(cost(d));
    parts.push(actions(d, drift));
    // Commit subjects and record text, read in a terminal or by an agent.
    ktesio_model::printable(&parts.join("\n")).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest::{Learn, TierCost, Waiting};

    fn finding(kind: &'static str, id: &str, files: &[&str], records: &[(&str, &str)]) -> Finding {
        Finding {
            kind,
            severity: "warn",
            id: id.to_string(),
            msg: format!("{id} names src/old.rs, which matches no file"),
            files: files.iter().map(|f| f.to_string()).collect(),
            records: records
                .iter()
                .map(|(i, t)| (i.to_string(), t.to_string()))
                .collect(),
        }
    }

    fn waiting(id: &str, used: i64, leash: i64, commits: usize) -> Waiting {
        Waiting {
            id: id.to_string(),
            used,
            leash,
            commits,
            ..Default::default()
        }
    }

    /// int-zcfdj6#ac6: the most pressing five, and each only for what is there.
    #[test]
    fn actions_follow_what_the_digest_holds() {
        let d = DigestOut {
            waiting: vec![
                waiting("asm-aaaaaa", 2, 2, 3),
                waiting("asm-bbbbbb", 1, 1, 0),
            ],
            questions: vec![
                ("qst-aaaaaa".into(), "One?".into()),
                ("qst-bbbbbb".into(), "Two?".into()),
            ],
            learn: vec![Learn {
                times: 2,
                ..Default::default()
            }],
            cost: vec![TierCost::default()],
            wasted_share: 0.25,
            planning_share: 0.6,
            ..Default::default()
        };
        let drift = [
            finding(
                "ref-changed",
                "dec-aaaaaa",
                &["docs/prd.md"],
                &[("dec-aaaaaa", "A"), ("dec-bbbbbb", "B")],
            ),
            finding("gone", "dec-cccccc", &[], &[]),
        ];
        let lines: Vec<String> = actions(&d, &drift).lines().map(str::to_string).collect();
        assert_eq!(
            lines,
            [
                "**Suggested actions**",
                "",
                "1. Settle `asm-aaaaaa` first: its leash is spent (2/2), as is 1 more, so tasks built on them pause. `ktb accept asm-aaaaaa` if it holds, `ktb reject asm-aaaaaa --note \"why\"` if not (`--revert` undoes its 3 commits).",
                "2. Run the `ktb-check` skill on the 2 records over changed files: it supersedes each one that no longer holds (`ktb record <kind> --title \"…\" --supersedes <id>`). It also fixes the 1 other finding.",
                "3. Answer the 2 open questions: record each answer with `ktb record decision --title \"…\" --supersedes <id>`.",
                "4. Run the `ktb-learn` skill: it turns the failed attempts into lessons or controls.",
                "5. Rolled-back work took 25% of the tokens: settle assumptions sooner, or lower `[guard] leash` in `ktesio.toml` so fewer tasks build on one.",
            ]
        );
        // With room for it, a planning share over half is named.
        let d = DigestOut {
            cost: vec![TierCost::default()],
            planning_share: 0.6,
            wasted_share: 0.09,
            ..Default::default()
        };
        assert_eq!(
            actions(&d, &[]),
            "**Suggested actions**\n\n1. Planning took 60% of the tokens, more than the tasks: `ktb report` shows the cost per merged change.\n"
        );
        // Shares with no cost rows are about nothing the digest shows.
        let d = DigestOut {
            planning_share: 1.0,
            ..Default::default()
        };
        assert!(actions(&d, &[]).starts_with("**Suggested actions** · nothing here needs you"));
    }

    /// int-zcfdj6#ac4, #ac5: a record over several changed files names the
    /// first, and the ninth record is left to `ktb check`.
    #[test]
    fn drift_rows_are_grouped_and_cut() {
        let titles: Vec<String> = (0..9).map(|i| format!("Rule {i}")).collect();
        let ids: Vec<String> = (0..9).map(|i| format!("dec-00000{i}")).collect();
        let mut drift: Vec<Finding> = (0..9)
            .map(|i| finding("stale", &ids[i], &["src/b.rs"], &[(&ids[i], &titles[i])]))
            .collect();
        drift.push(finding(
            "stale",
            "dec-zzzzzz",
            &["src/a.rs", "src/b.rs", "src/c.rs"],
            &[("dec-zzzzzz", "Wide")],
        ));
        let s = drifted(&drift).unwrap();
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(
            lines[0],
            "**Drift** · 10 records cover files that changed. Are they still true?"
        );
        assert_eq!(lines[4], "| `src/a.rs` +2 more | `dec-zzzzzz` | Wide   |");
        assert_eq!(lines[5], "| `src/b.rs`         | `dec-000000` | Rule 0 |");
        assert_eq!(lines[6], "|                    | `dec-000001` | Rule 1 |");
        assert_eq!(lines.len(), 2 + 2 + 8 + 2, "{s}");
        assert_eq!(lines[13], "… 2 more: `ktb check`");
    }

    #[test]
    fn cells_are_cut_on_a_clause_or_a_phrase() {
        assert_eq!(
            brief("Rows  keep\narrival order", 56),
            "Rows keep arrival order"
        );
        // A clause that fits, and never the Conventional Commits type alone.
        assert_eq!(
            brief(
                "refactor(ktesio-index): split the walker from the parser; the parser now owns its buffers and the walker only yields paths",
                72
            ),
            "refactor(ktesio-index): split the walker from the parser…"
        );
        assert_eq!(
            brief(
                "refactor(ktesio-index): split the walker from the parser and let the parser own all of its buffers",
                72
            ),
            "refactor(ktesio-index): split the walker from the parser and let…"
        );
        assert_eq!(
            brief(
                "Rejected: Records-only tasks count no tokens; digest rows name their default figures",
                56
            ),
            "Rejected: Records-only tasks count no tokens…"
        );
        // No clause: whole words, and none that only leads on.
        let cut = brief(
            "fix(verify): say why a repo-wide check failed, and how to commit what it held (#145)",
            72,
        );
        assert_eq!(
            cut,
            "fix(verify): say why a repo-wide check failed, and how to commit what…"
        );
        assert!(cut.chars().count() <= 72);
        // One word longer than the cell.
        assert_eq!(brief(&"x".repeat(80), 20).chars().count(), 20);
        // A code span the cut opened is closed again.
        assert_eq!(
            brief(
                "`since_arg` gives git `--since=@N +0000` so that early times are read as unix seconds",
                40
            ),
            "`since_arg` gives git `--since=@N`…"
        );
    }

    #[test]
    fn markup_in_a_cell_is_escaped() {
        assert_eq!(brief("a | b", 56), "a \\| b");
        assert_eq!(brief("keep src/**/*.rs", 56), "keep src/\\*\\*/\\*.rs");
        assert_eq!(brief("add <id> where n < 3", 56), "add \\<id> where n < 3");
        assert_eq!(brief("`a*b <c>` stays", 56), "`a*b <c>` stays");
        assert_eq!(code("a|b"), "`a\\|b`");
    }

    #[test]
    fn numbers_and_counts() {
        assert_eq!(num(0), "0");
        assert_eq!(num(999), "999");
        assert_eq!(num(1_000), "1,000");
        assert_eq!(num(1_234_567), "1,234,567");
        assert_eq!(count(1, "commit"), "1 commit");
        assert_eq!(count(0, "commit"), "0 commits");
    }

    #[test]
    fn a_table_pads_every_column() {
        let t = table(
            &["Tier", "Tokens"],
            &[1],
            &[
                vec!["fast".into(), "24,000".into()],
                vec!["balanced".into(), "1,275,000".into()],
            ],
        );
        assert_eq!(
            t,
            "| Tier     |    Tokens |\n\
             | -------- | --------: |\n\
             | fast     |    24,000 |\n\
             | balanced | 1,275,000 |\n"
        );
    }
}
