//! Observations belong to the operator. They cannot grant an action.
use super::{control, now};
use ktesio_model::{Error, Repo, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Evidence {
    started_at: Option<u64>,
    condition: String,
    next_proof: String,
    warn_s: Option<u64>,
    pause_s: Option<u64>,
    review_after: Option<u64>,
    events: Vec<Event>,
    costs: Costs,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Event {
    at: u64,
    kind: Kind,
    id: String,
    #[serde(default)]
    stage: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Proof,
    Attempt,
    Prerequisite,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    diagnostic: String,
    investment: String,
    defer: String,
    estimated_seconds: u64,
    cost: String,
    decision: String,
}

impl Review {
    fn valid(&self) -> bool {
        self.estimated_seconds > 0
            && [
                &self.diagnostic,
                &self.investment,
                &self.defer,
                &self.cost,
                &self.decision,
            ]
            .iter()
            .all(|v| !v.trim().is_empty())
    }
}

fn read<T: serde::de::DeserializeOwned + Default>(repo: &Repo, name: &str) -> Result<T> {
    if std::env::var_os("KTESIO_CONTROL_DIR").is_none() {
        return Ok(T::default());
    }
    let path = control(repo)?.join(name);
    match fs::read(&path) {
        Ok(buf) => {
            serde_json::from_slice(&buf).map_err(|e| Error::usage(format!("invalid {name}: {e}")))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn first_plan(store: &ktesio_store::Store, aliases: &[String]) -> Result<Option<u64>> {
    store
        .conn
        .query_row(
            "SELECT MIN(at) FROM slices WHERE intent IN (SELECT value FROM json_each(?1))",
            [json!(aliases).to_string()],
            |r| {
                r.get::<_, Option<i64>>(0)
                    .map(|v| v.map(|t| t.max(0) as u64))
            },
        )
        .map_err(|e| Error::env(e.to_string()))
}

// Snapshot absolute deadlines, never a ticking duration. Approvals compare the
// snapshot again on dispatch, when deadlines are evaluated against the clock.
pub(super) fn snapshot(
    repo: &Repo,
    store: &ktesio_store::Store,
    task: &ktesio_guard::Task,
    body: &str,
    aliases: &[String],
) -> Result<Value> {
    // All status-only moves keep the original intent's operator evidence.
    let mut ledgers = Vec::new();
    if !aliases.iter().all(|a| ktesio_model::valid_id(a)) {
        return Err(Error::usage("invalid outcome intent"));
    }
    if std::env::var_os("KTESIO_CONTROL_DIR").is_some() {
        let dir = control(repo)?;
        for alias in aliases {
            for prefix in ["outcome", "metered", "merges"] {
                if dir.join(format!("{prefix}-{alias}.json")).try_exists()? {
                    ledgers.push(alias);
                    break;
                }
            }
        }
    }
    // A status-only join can have several predecessors. Never discard an
    // existing ledger or approve more work from a partial view of spend.
    let operator = !ledgers.is_empty();
    let id = ledgers
        .first()
        .copied()
        .or_else(|| aliases.last())
        .unwrap_or(&task.intent);
    let conflicts = if ledgers.len() > 1 {
        ledgers
    } else {
        Vec::new()
    };
    let e: Evidence = read(repo, &format!("outcome-{id}.json"))?;
    let last_charge: Option<String> = read(repo, &format!("metered-{id}.json"))?;
    let unreconciled = e.costs.reconciled != last_charge;
    let local = ktesio_model::outcome::active(repo);
    let planned = first_plan(store, aliases)?.unwrap_or_else(now);
    let start = e.started_at.unwrap_or(planned);
    let (warn, pause, limit) = (
        e.warn_s.unwrap_or(1800),
        e.pause_s.unwrap_or(5400),
        e.review_after.unwrap_or(2),
    );
    let clock = now();
    if start > clock || warn == 0 || pause < warn || limit == 0 {
        return Err(Error::usage("invalid progress clock or thresholds"));
    }
    if e.costs.intervals.iter().any(|i| {
        i.start > i.end
            || i.end > clock
            || !matches!(i.kind.as_str(), "ci" | "human_wait" | "prerequisite")
    }) {
        return Err(Error::usage("invalid outcome interval"));
    }
    if e.costs.accepted && !e.events.iter().any(|v| matches!(v.kind, Kind::Proof)) {
        return Err(Error::usage("accepted cost requires proof"));
    }
    let mut previous = start;
    let mut last = start;
    let mut proof = None;
    let (mut high, mut misses, mut prerequisites) = (0, 0u64, 0u64);
    let mut seen = BTreeSet::new();
    for event in &e.events {
        if event.at < previous
            || event.at > clock
            || event.id.trim().is_empty()
            || !seen.insert(&event.id)
        {
            return Err(Error::usage(
                "outcome events need ordered times and unique evidence IDs",
            ));
        }
        previous = event.at;
        match event.kind {
            Kind::Proof => {
                if event.stage <= high {
                    return Err(Error::usage("proof must advance the accepted stage"));
                }
                last = event.at;
                proof = Some(&event.id);
                high = event.stage;
                misses = 0;
                prerequisites = 0;
            }
            // Only proof advances an outcome. A claim of reaching a higher
            // stage without evidence must never suppress review.
            Kind::Attempt => misses += 1,
            Kind::Prerequisite => prerequisites += 1,
        }
    }
    let merges: Vec<(u64, String)> = read(repo, &format!("merges-{id}.json"))?;
    prerequisites += merges
        .iter()
        .filter(|(at, key)| *at >= last && !seen.contains(key))
        .count() as u64;
    let condition = if e.condition.trim().is_empty() {
        body.trim()
    } else {
        e.condition.trim()
    };
    let next = if e.next_proof.trim().is_empty() {
        "Identify the smallest check that advances the acceptance condition."
    } else {
        e.next_proof.trim()
    };
    let mut result = json!({"ledger":id,"conflicting_ledgers":conflicts,"aliases":aliases,"last_metered":last_charge,"cost_blocked":!conflicts.is_empty() || unreconciled || e.costs.blocked(),"costs":e.costs,"condition":condition,"criteria":task.acs,"started_at":start,"last_advanced_at":last,"proof":proof,"stage":high,
        "prerequisites":prerequisites,"misses":misses,"review_after":limit,
        "warn_at":last.saturating_add(warn),"pause_at":last.saturating_add(pause),"next_proof":next});
    result["observation"] = json!(if operator { "operator" } else { "unmeasured" });
    // A broken local journal holds discretionary work but cannot prevent
    // inspection or an independently approved rollback.
    if local.is_err() {
        result["observation_error"] = json!("check the shared journal with ktb workflow focus");
    }
    if let Ok(Some(o)) = local {
        result["parent"] = json!(o.parent);
        result["parent_condition"] = json!(o.condition);
        result["parent_started_at"] = json!(o.started_at);
        let shared = o.summary()?;
        result["shared"] = json!(shared);
        result["model_usage"] = super::pricing::summary(&o.usage);
        let parent_last = shared.last_advanced_at;
        let parent_warn = parent_last.saturating_add(1800);
        let parent_pause = parent_last.saturating_add(5400);
        if !operator {
            result["condition"] = json!(o.condition);
            result["started_at"] = json!(o.started_at);
            result["proof"] = json!(shared.proof);
            result["stage"] = json!(shared.stage);
            if shared.observations > 0 {
                result["observation"] = json!("shared");
            }
        }
        // Local proof can advance a local clock. A protected clock, even
        // the plan-time fallback in a managed checkout, stays independent.
        let child = operator || ktesio_model::managed(repo)? || shared.proof.is_none();
        let earlier = |local: u64, protected: u64| if child { local.min(protected) } else { local };
        result["last_advanced_at"] = json!(earlier(parent_last, last));
        result["warn_at"] = json!(earlier(parent_warn, last.saturating_add(warn)));
        result["pause_at"] = json!(earlier(parent_pause, last.saturating_add(pause)));
        if !operator {
            result["prerequisites"] = json!(shared.prerequisites);
            result["misses"] = json!(shared.misses);
        }
    } else if !operator && result["observation_error"].is_null() {
        result["next_proof"] = json!(
            "No shared observations. Select the original acceptance intent with ktb workflow focus INTENT before supporting work."
        );
    }
    Ok(result)
}

pub(super) fn merged(dir: &std::path::Path, repo: &Repo, intent: &str, key: &str) -> Result<()> {
    let name = format!("merges-{intent}.json");
    let mut rows: Vec<(u64, String)> = read(repo, &name)?;
    rows.push((now(), key.to_string()));
    ktesio_model::write_atomic(&dir.join(name), json!(rows).to_string().as_bytes())
        .map_err(Into::into)
}

pub(super) fn report(s: &Value, at: u64) -> Value {
    let p = &s["progress"];
    let mut reasons = vec![];
    if !p["observation_error"].is_null() {
        reasons.push("observations");
    }
    if at >= p["pause_at"].as_u64().unwrap() {
        reasons.push("elapsed")
    }
    for k in ["misses", "prerequisites"] {
        if p[k].as_u64() >= p["review_after"].as_u64() || p["shared"][k].as_u64().unwrap_or(0) >= 2
        {
            reasons.push(k)
        }
    }
    let state = if p["cost_blocked"] == true {
        reasons.push("cost");
        "budget_hold"
    } else if !reasons.is_empty() {
        "review"
    } else if at >= p["warn_at"].as_u64().unwrap() {
        "warning"
    } else if p["observation"] == "unmeasured" {
        "unmeasured"
    } else {
        "tracking"
    };
    json!({"task":s["task"]["id"],"intent":s["task"]["intent"],"state":state,"reasons":reasons,
        "idle_s":at.saturating_sub(p["last_advanced_at"].as_u64().unwrap()),"progress":p})
}

pub(super) fn guard(s: &Value, action: &str, review: Option<&Review>) -> Result<()> {
    if matches!(action, "rollback" | "confirm" | "complete") {
        return Ok(());
    }
    if !s["progress"]["observation_error"].is_null() {
        return Err(Error::usage(
            "repair the shared outcome journal before dispatch",
        ));
    }
    if s["progress"]["conflicting_ledgers"] != json!([]) {
        return Err(Error::usage(
            "reconcile conflicting outcome ledgers before dispatch",
        ));
    }
    if s["progress"]["cost_blocked"] == true {
        return Err(Error::usage(
            "reconcile the last metered action. Projected spend may be unknown or exceed the available budget after reserving cleanup",
        ));
    }
    if report(s, now())["state"] == "review" && !review.is_some_and(Review::valid) {
        return Err(Error::usage(
            "outcome stalled. Read ktb workflow progress TASK and review the smallest diagnostic, investment, deferral, time and cost before another action",
        ));
    }
    Ok(())
}

// Dollar values are operator-reconciled integer microdollars for the
// condition, not inferred from task token estimates or a reservation.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Costs {
    reconciled: Option<String>,
    model_usd_micro: Option<u64>,
    infrastructure_usd_micro: Option<u64>,
    next_usd_micro: Option<u64>,
    limit_usd_micro: Option<u64>,
    cleanup_usd_micro: Option<u64>,
    accepted: bool,
    intervals: Vec<Interval>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Interval {
    kind: String,
    start: u64,
    end: u64,
}

impl Costs {
    fn total(&self) -> Option<u64> {
        self.model_usd_micro?
            .checked_add(self.infrastructure_usd_micro?)
    }
    fn blocked(&self) -> bool {
        self.limit_usd_micro.is_some_and(|limit| {
            self.total()
                .and_then(|v| v.checked_add(self.cleanup_usd_micro?))
                .is_none_or(|v| v >= limit || self.next_usd_micro.is_none_or(|n| n > limit - v))
        })
    }
}

fn duration(mut ranges: Vec<(u64, u64)>) -> u64 {
    ranges.sort_unstable();
    let (mut total, mut end) = (0, 0);
    for (a, b) in ranges {
        total += b.saturating_sub(a.max(end));
        end = end.max(b);
    }
    total
}

fn capacity() -> Value {
    let cpus = std::thread::available_parallelism().ok().map(|n| n.get());
    #[cfg(target_os = "macos")]
    let line = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim_start_matches('{')
                .to_owned()
        });
    #[cfg(target_os = "linux")]
    let line = fs::read_to_string("/proc/loadavg").ok();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let line: Option<String> = None;
    let load = line
        .as_ref()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
    let busy = load.zip(cpus).map(|(l, n)| l >= n as f64);
    json!({"available_cpus":cpus,"load_1m":load,"high_load":busy})
}

pub(super) fn preview(
    repo: &Repo,
    store: &ktesio_store::Store,
    cfg: &ktesio_model::Config,
    s: &Value,
) -> Result<Value> {
    let mut report = report(s, now());
    let costs: Costs = serde_json::from_value(s["progress"]["costs"].clone())
        .map_err(|e| Error::usage(e.to_string()))?;
    let mut ranges = vec![];
    let mut external = json!({});
    for kind in ["ci", "human_wait", "prerequisite"] {
        let intervals = costs
            .intervals
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| (i.start * 1000, i.end * 1000))
            .collect::<Vec<_>>();
        ranges.extend(&intervals);
        external[kind] = json!(duration(intervals));
    }
    let id = s["task"]["id"].as_str().unwrap();
    let aliases = s["progress"]["aliases"].to_string();
    let mut timings = std::collections::BTreeMap::new();
    let mut unknown_times = 0u64;
    let mut samples = vec![];
    let (mut retry, mut measured, mut estimated, mut suspect, mut verify) =
        (0u64, 0u64, 0u64, 0, 0u64);
    let db = |e: ktesio_store::rusqlite::Error| Error::env(e.to_string());
    let mut q=store.conn.prepare("SELECT o.task,o.at,o.ms,o.tokens,o.estimated,o.retries,o.host,o.id FROM outcomes o JOIN slices sl ON sl.id=o.slice WHERE sl.intent IN (SELECT value FROM json_each(?1)) AND o.planning=0 ORDER BY o.id DESC").map_err(db)?;
    let mut rows = q.query([aliases]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let number = |i| r.get::<_, i64>(i).map(|n| n.max(0) as u64).map_err(db);
        let end = number(1)?.saturating_mul(1000);
        let task = r.get::<_, String>(0).map_err(db)?;
        // A host can supply worker time in outcomes.ms. Use the independent
        // verification receipt for hosted work, never the worker duration.
        let ms = if r.get::<_, String>(6).map_err(db)?.is_empty() {
            number(2)?
        } else {
            if !timings.contains_key(&task) {
                let history = ktesio_verify::verification_history(repo, &task)?;
                let times: std::collections::BTreeMap<_, _> = history["receipts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| Some((v["outcome"].as_u64()?, v["duration_ms"].as_u64()?)))
                    .collect();
                timings.insert(task.clone(), times);
            }
            timings[&task].get(&number(7)?).copied().unwrap_or_else(|| {
                unknown_times += 1;
                0
            })
        };
        let tokens = number(3)?;
        if ms > 0 && task == id && samples.len() < 20 {
            samples.push(ms)
        }
        ranges.push((end.saturating_sub(ms), end));
        verify = verify.saturating_add(ms);
        if number(5)? > 0 {
            retry = retry.saturating_add(ms)
        }
        if number(4)? > 0 {
            estimated = estimated.saturating_add(tokens)
        } else if tokens >= 1_000_000 {
            suspect += 1
        } else {
            measured = measured.saturating_add(tokens)
        }
    }
    let mut source = "task";
    if samples.is_empty() {
        source = "project";
        let mut history=store.conn.prepare("SELECT ms FROM outcomes WHERE planning=0 AND host='' AND pass=1 AND ms>0 ORDER BY id DESC LIMIT 20").map_err(db)?;
        for row in history.query_map([], |r| r.get::<_, i64>(0)).map_err(db)? {
            samples.push(row.map_err(db)? as u64);
        }
    }
    samples.sort_unstable();
    let percentile = |p: usize| {
        samples
            .get((samples.len() * p).div_ceil(100).saturating_sub(1))
            .copied()
    };
    let deadline = cfg.verify.timeout_s;
    let capacity = capacity();
    let risk = percentile(90).is_some_and(|ms| deadline > 0 && ms >= deadline.saturating_mul(1000));
    report["forecast"] = json!({"source":source,"samples":samples.len(),"median_ms":percentile(50),"p90_ms":percentile(90),
        "command_timeout_s":deadline,"check_deadlines":risk,"capacity":capacity,
        "suggestion":if capacity["high_load"]==true {"Wait for capacity or isolate the job. Keep individual deadlines."}else if risk{"Compare individual command budgets with recent attempt times before starting."}else if samples.is_empty(){"No verification timing history."}else{"Check available time against the recent attempts."}});
    report["usage"] = json!({"unknown_durations":unknown_times,"verify_ms":verify,"retry_ms":retry,"interval_ms":external,"combined_elapsed_ms":duration(ranges),
        "reported_tokens":measured,"estimated_tokens":estimated,"suspect_token_entries":suspect,
        "total_usd_micro":costs.total(),"per_accepted_usd_micro":if costs.accepted{costs.total()}else{None},
        "remaining_usd_micro":costs.limit_usd_micro.zip(costs.total()).zip(costs.cleanup_usd_micro).map(|((l,t),c)|l.saturating_sub(t).saturating_sub(c))});
    report["usage"]["api_estimate_usd_micro"] =
        s["progress"]["model_usage"]["estimated_usd_micro"].clone();
    Ok(report)
}
