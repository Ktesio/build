//! `ktb run --intent ID`: drive a goal to done, one fresh headless host
//! session per unfinished intent under it, in build order. Progress is
//! re-derived from records and git before each step (`goal_view`), so a
//! rerun resumes at the first unfinished intent. Every call the run causes
//! is metered in the `spend` state table: the sessions here, and each
//! attempt of the `ktb run` they start (they inherit [`ENV`]). Nothing
//! starts once the cap is reached.

use std::time::Instant;

use ktesio_hosts::Usage;
use ktesio_model::{Config, Error, Kind, Repo, Result};
use ktesio_store::Store;
use ktesio_store::rusqlite::{OptionalExtension, params};
use serde::Serialize;

/// Names the goal run that nested `ktb run` calls meter against.
pub const ENV: &str = "KTESIO_GOAL_RUN";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Cap {
    /// USD; 0 = none.
    pub usd: f64,
    /// Tokens; 0 = none.
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Spent {
    pub tokens: u64,
    pub usd: f64,
    /// Some call reported no cost.
    pub usd_partial: bool,
}

fn st(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(format!("state: {e}"))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn spent(store: &Store, run: &str) -> Result<Spent> {
    store
        .conn
        .query_row(
            "SELECT coalesce(sum(tokens), 0), coalesce(sum(usd), 0), count(*) - count(usd) FROM spend WHERE run=?1",
            [run],
            |r| {
                Ok(Spent {
                    tokens: r.get::<_, i64>(0)? as u64,
                    usd: r.get(1)?,
                    usd_partial: r.get::<_, i64>(2)? > 0,
                })
            },
        )
        .map_err(st)
}

/// Why nothing more may start, if the cap is reached.
pub fn over(cap: Cap, s: Spent) -> Option<String> {
    if cap.tokens > 0 && s.tokens >= cap.tokens {
        return Some(format!("token cap reached: {} of {}", s.tokens, cap.tokens));
    }
    if cap.usd > 0.0 {
        if s.usd >= cap.usd {
            return Some(format!(
                "cost cap reached: ${:.2} of ${:.2}",
                s.usd, cap.usd
            ));
        }
        if s.usd_partial && cap.tokens == 0 {
            return Some(
                "a call reported no cost, so the USD cap cannot be enforced; rerun with --max-tokens"
                    .into(),
            );
        }
    }
    None
}

/// Record one call's usage against a goal run.
pub fn meter(store: &Store, run: &str, what: &str, u: &Usage) -> Result<()> {
    store
        .conn
        .execute(
            "INSERT INTO spend(run, at, what, tokens, usd) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![run, now(), what, u.total() as i64, u.usd],
        )
        .map_err(st)?;
    Ok(())
}

/// The goal run a nested `ktb run` meters against: from [`ENV`], when that
/// run exists in this clone's state.
pub fn from_env(store: &Store) -> Result<Option<(String, Cap)>> {
    let Some(run) = std::env::var(ENV).ok().filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    store
        .conn
        .query_row(
            "SELECT max_usd, max_tokens FROM goal_runs WHERE id=?1",
            [&run],
            |r| {
                Ok(Cap {
                    usd: r.get(0)?,
                    tokens: r.get::<_, i64>(1)? as u64,
                })
            },
        )
        .optional()
        .map_err(st)
        .map(|c| c.map(|c| (run, c)))
}

pub struct GoalArgs {
    pub intent: String,
    pub host: Option<String>,
    pub dry_run: bool,
    pub cap: Cap,
}

#[derive(Debug, Default, Serialize)]
pub struct Step {
    pub intent: String,
    pub title: String,
    /// done after its session.
    pub done: bool,
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    pub ms: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reply: String,
}

#[derive(Debug, Default, Serialize)]
pub struct GoalOut {
    pub goal: String,
    /// The goal run's id; empty on a dry run.
    pub run: String,
    pub runner: String,
    pub pass: bool,
    /// Why the run stopped before the goal was done.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stopped: String,
    pub steps: Vec<Step>,
    /// Dry run: unfinished intents in the order they would be built.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    pub cap: Cap,
    pub spent: Spent,
    pub ms: u64,
}

fn prompt(p: &ktesio_model::Part) -> String {
    let mut s = format!(
        "You are building one intent in this repository, unattended: nobody will answer questions. MCP is off, so use Ktesio Build through its CLI (`ktb <tool> --json`).\n\nIntent {}: {}\n{}\n",
        p.id,
        p.title,
        p.body.trim()
    );
    if !p.missing.is_empty() {
        s.push_str(&format!(
            "\nChecks no test cites yet: {}\n",
            p.missing.join(", ")
        ));
    }
    s.push_str(&format!(
        "\nFollow the kb-build skill (.agents/skills/kb-build/SKILL.md) on its unattended path: `ktb pack`, describe the tasks with `acs` from this intent, `ktb plan` with intent {id} (take each recommended answer and record it as a decision tagged unattended), then `ktb run <slice> --json`, which runs, verifies and commits each task. Do not edit code yourself and never commit by hand. Done when `ktb status --left --json` no longer lists {id}.\n\nWhen you finish, reply with one line: what was built, or why it stopped.",
        id = p.id
    ));
    s
}

pub fn run(repo: &Repo, cfg: &Config, store: &mut Store, a: GoalArgs) -> Result<GoalOut> {
    let t0 = Instant::now();
    let (records, _) = repo.load(&Kind::ALL)?;
    match records.iter().find(|r| r.meta.id == a.intent) {
        Some(r) if r.meta.kind == Kind::Intent => {}
        _ => {
            return Err(Error::usage(format!(
                "{} is not an intent; pass a goal or intent id (`ktb status --left` lists them)",
                a.intent
            )));
        }
    }
    let cap = Cap {
        usd: if a.cap.usd > 0.0 {
            a.cap.usd
        } else {
            cfg.run.max_usd
        },
        tokens: if a.cap.tokens > 0 {
            a.cap.tokens
        } else {
            cfg.run.max_tokens
        },
    };
    if cap.usd <= 0.0 && cap.tokens == 0 {
        return Err(Error::usage(
            "a goal run needs a cap: --max-usd N, --max-tokens N, or [run] max_usd / max_tokens",
        ));
    }
    let view = ktesio_model::goal_view(&repo.root, &records, &a.intent)
        .ok_or_else(|| Error::usage(format!("{} is superseded", a.intent)))?;
    if !view.git_ok {
        return Err(Error::env("git did not run, so progress is unknown"));
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let (runner, host) = crate::runner::runner(cfg, a.host.as_deref(), home.as_deref())?;
    let tier_name = if ktesio_guard::TIERS.contains(&cfg.run.goal_tier.as_str()) {
        cfg.run.goal_tier.clone()
    } else {
        "balanced".into()
    };
    let tier = crate::runner::tier_cfg(cfg, &host, &tier_name);
    let mut out = GoalOut {
        goal: a.intent.clone(),
        runner: runner.key().into(),
        cap,
        ..Default::default()
    };
    if a.dry_run {
        out.pass = view.done;
        out.order = unfinished_order(repo, &records, &a.intent);
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(out);
    }
    let id = ktesio_model::new_id("run");
    store
        .conn
        .execute(
            "INSERT INTO goal_runs(id, goal, at, max_usd, max_tokens, status) VALUES(?1, ?2, ?3, ?4, ?5, 'running')",
            params![id, a.intent, now(), cap.usd, cap.tokens as i64],
        )
        .map_err(st)?;
    out.run = id.clone();
    let mut last: Option<String> = None;
    loop {
        let (records, _) = repo.load(&Kind::ALL)?;
        let Some(view) = ktesio_model::goal_view(&repo.root, &records, &a.intent) else {
            out.stopped = format!("{} was superseded", a.intent);
            break;
        };
        if view.done {
            out.pass = true;
            break;
        }
        let Some(part) = view.next else {
            out.stopped = "no intent is ready: depends_on links form a cycle".into();
            break;
        };
        if last.as_deref() == Some(part.id.as_str()) {
            let reply = out.steps.last().map(|s| s.reply.as_str()).unwrap_or("");
            out.stopped = format!("{} is not done after its session: {reply}", part.id);
            break;
        }
        if let Some(why) = over(cap, spent(store, &id)?) {
            out.stopped = why;
            break;
        }
        let ex = ktesio_hosts::exec(
            &runner,
            &repo.root,
            &tier_name,
            &tier,
            &prompt(&part),
            ktesio_hosts::Limits {
                timeout_s: cfg.run.session_s,
                // Planning changes no file for a while; nested runs watch
                // their own attempts.
                stall_s: 0,
            },
            &[
                (ENV, id.clone()),
                ("KTESIO_INTENT", part.id.clone()),
                ("KTESIO_TIER", tier_name.clone()),
                ("KTESIO_MODEL", tier.model.clone()),
                ("KTESIO_EFFORT", tier.effort.clone()),
            ],
        );
        let ex = match ex {
            Ok(ex) => ex,
            Err(e) => {
                out.stopped = format!("{} session did not start: {e}", part.id);
                break;
            }
        };
        meter(store, &id, &format!("session {}", part.id), &ex.usage)?;
        let (records, _) = repo.load(&Kind::ALL)?;
        let done = ktesio_model::goal_view(&repo.root, &records, &part.id).is_some_and(|v| v.done);
        out.steps.push(Step {
            intent: part.id.clone(),
            title: part.title.clone(),
            done,
            tokens: ex.usage.total(),
            usd: ex.usage.usd,
            ms: ex.ms,
            reply: ex.reply.clone(),
        });
        last = Some(part.id);
    }
    out.spent = spent(store, &id)?;
    let status = if out.pass { "done" } else { "stopped" };
    store
        .conn
        .execute(
            "UPDATE goal_runs SET status=?2 WHERE id=?1",
            params![id, status],
        )
        .map_err(st)?;
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

/// Unfinished intents under `goal`, in the order a run would build them,
/// assuming each finishes.
fn unfinished_order(repo: &Repo, records: &[ktesio_model::Record], goal: &str) -> Vec<String> {
    let left = ktesio_model::status(
        repo,
        &Config::default(),
        None,
        ktesio_model::StatusArgs {
            left: true,
            slice: None,
        },
    )
    .ok()
    .and_then(|s| s.left);
    let mut under = std::collections::HashSet::new();
    let mut stack = vec![goal.to_string()];
    while let Some(id) = stack.pop() {
        if under.insert(id.clone()) {
            if let Some(r) = records.iter().find(|r| r.meta.id == id) {
                stack.extend(
                    r.meta
                        .links
                        .iter()
                        .filter_map(|l| l.strip_prefix("depends_on:"))
                        .map(str::to_string),
                );
            }
        }
    }
    left.map(|l| {
        l.intents
            .into_iter()
            .filter(|i| under.contains(&i.id))
            .map(|i| format!("{}  {}", i.id, i.title))
            .collect()
    })
    .unwrap_or_default()
}

pub fn human(o: &GoalOut) -> String {
    let mut s = String::new();
    for st in &o.steps {
        let usd = st.usd.map(|u| format!(" ${u:.3}")).unwrap_or_default();
        s.push_str(&format!(
            "{} {:<4} {} tokens{usd} {:.1} s  {}\n",
            st.intent,
            if st.done { "done" } else { "open" },
            st.tokens,
            st.ms as f64 / 1000.0,
            st.title
        ));
    }
    for l in &o.order {
        s.push_str(&format!("next {l}\n"));
    }
    if !o.stopped.is_empty() {
        s.push_str(&format!("stopped: {}\n", o.stopped));
    }
    let cap = match (o.cap.usd > 0.0, o.cap.tokens > 0) {
        (true, true) => format!("${:.2} / {} tokens", o.cap.usd, o.cap.tokens),
        (true, false) => format!("${:.2}", o.cap.usd),
        _ => format!("{} tokens", o.cap.tokens),
    };
    s.push_str(&format!(
        "{} {} · {} · {} tokens · ${:.3}{} of cap {cap} · {:.1} s\n",
        o.goal,
        if o.pass { "done" } else { "not done" },
        o.runner,
        o.spent.tokens,
        o.spent.usd,
        if o.spent.usd_partial { "+" } else { "" },
        o.ms as f64 / 1000.0
    ));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps() {
        let s = |tokens, usd, usd_partial| Spent {
            tokens,
            usd,
            usd_partial,
        };
        let usd = Cap {
            usd: 1.0,
            tokens: 0,
        };
        assert_eq!(over(usd, s(10, 0.5, false)), None);
        assert!(over(usd, s(10, 1.0, false)).unwrap().contains("cost cap"));
        assert!(
            over(usd, s(10, 0.1, true))
                .unwrap()
                .contains("--max-tokens")
        );
        let both = Cap {
            usd: 1.0,
            tokens: 100,
        };
        assert_eq!(over(both, s(10, 0.1, true)), None);
        assert!(over(both, s(100, 0.1, true)).unwrap().contains("token cap"));
    }
}
