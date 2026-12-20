//! `ktb run`: drive a planned slice headless with no model choice by
//! hand. For each task, in group order: build the prompt from the task and
//! its context pack (computed here, zero tokens), run it on the tier `plan`
//! chose through the host's CLI, then `verify`. A failure retries once at
//! the same tier with the failure in the prompt, then escalates one tier,
//! then stops that branch only; its dependents are skipped and its work is
//! stashed. Other branches continue only after a confirmed save or a
//! clean tree. A host failure (an outage or a quota, not the model)
//! stops the whole run with no outcome recorded and the slice still open.

use std::collections::BTreeSet;
use std::time::Instant;

use ktesio_hosts::{Runner, Usage};
use ktesio_model::{Config, Error, Repo, Result, Tier, git, git_write, signal};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Attempt {
    pub tier: String,
    pub model: String,
    pub effort: String,
    pub ok: bool,
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    pub ms: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub failure: String,
}

#[derive(Debug, Default, Serialize)]
pub struct TaskRun {
    pub id: String,
    pub goal: String,
    pub group: i64,
    /// done, stopped, paused (an assumption needs settling, or a git
    /// operation finishing, which ends the run), skipped (a dependency
    /// stopped or paused), capped (a goal run's cap is reached),
    /// interrupted (Ctrl-C, SIGTERM or SIGHUP, or the goal run it belongs
    /// to ended; its work stays in the tree),
    /// unavailable (the host failed: the task keeps its state, records no
    /// outcome for the attempt, and the run stops with its slice open), error (verify itself failed; its work
    /// stays in the tree and the run stops), removed (a re-plan dropped it
    /// mid-run; any work must be stashed before the run goes on),
    /// or planned (dry run).
    pub status: String,
    pub attempts: Vec<Attempt>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sha: String,
    /// The stash commit holding a stopped task's work (`git stash apply <sha>`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stash: String,
    /// Changes verify left out of the task's commit (see `VerifyOut`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct RunOut {
    pub slice: String,
    pub runner: String,
    pub pass: bool,
    pub tasks: Vec<TaskRun>,
    pub tokens: u64,
    pub usd: f64,
    /// True when some task's cost was not reported by the host.
    pub usd_partial: bool,
    /// The signal that ended the run early: SIGINT, SIGTERM or SIGHUP.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub interrupted: String,
    /// Why the run stopped early, other than a signal: `host unavailable:
    /// <error>`, `host refused: <why>` (its CLI does not know a flag ktb
    /// passes), `verify failed: <error>`, `no agent was started: <git's
    /// error>`, an unconfirmed stash, the end of its goal run, or a git
    /// operation nobody finished, which keeps every task from its commit.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stopped: String,
    pub ms: u64,
}

struct Row {
    id: String,
    idx: i64,
    grp: i64,
    goal: String,
    files: Vec<String>,
    depends: Vec<i64>,
    status: String,
}

fn rows(store: &Store, slice: &str) -> Result<Vec<Row>> {
    let st = |e: ktesio_store::rusqlite::Error| Error::env(ktesio_store::sql_error("state", &e));
    let mut q = store
        .conn
        .prepare("SELECT id, idx, grp, goal, files, depends, status FROM tasks WHERE slice=?1 ORDER BY grp, idx")
        .map_err(st)?;
    let v = q
        .query_map([slice], |r| {
            Ok(Row {
                id: r.get(0)?,
                idx: r.get(1)?,
                grp: r.get(2)?,
                goal: r.get(3)?,
                files: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                depends: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                status: r.get(6)?,
            })
        })
        .map_err(st)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(st)?;
    Ok(v)
}

/// Hosts `ktb run` can start headless. A host left out is used only when
/// named, so a repo that also lists one keeps running on the others.
fn headless(key: &str) -> bool {
    matches!(key, "claude" | "codex" | "copilot" | "zcode" | "opencode")
}

/// The first configured host with a headless adapter, else the first one.
fn default_host(cfg: &Config) -> Option<String> {
    cfg.tiers
        .keys()
        .find(|k| headless(k))
        .or_else(|| cfg.tiers.keys().next())
        .cloned()
}

/// The runner for this repo: `[run] cmd`, else the host given, configured
/// or in use, else the first configured host that can run headless.
pub fn runner(cfg: &Config, host: Option<&str>) -> Result<(Runner, String)> {
    if !cfg.run.cmd.is_empty() && host.is_none_or(|h| h == "cmd") {
        let h = if cfg.run.host.is_empty() {
            default_host(cfg).unwrap_or_default()
        } else {
            cfg.run.host.clone()
        };
        return Ok((Runner::Cmd(cfg.run.cmd.clone()), h));
    }
    let h = host
        .map(str::to_string)
        .or_else(|| (!cfg.run.host.is_empty()).then(|| cfg.run.host.clone()))
        .or_else(|| {
            ktesio_hosts::Env::from_process()
                .active()
                .map(|h| h.key().to_string())
                .filter(|k| headless(k))
        })
        .or_else(|| default_host(cfg))
        .ok_or_else(|| Error::env("no host configured; run `ktb init`"))?;
    let r = match h.as_str() {
        "claude" => Runner::Claude,
        "codex" => Runner::codex(cfg),
        "copilot" => Runner::Copilot,
        "zcode" => {
            let env = ktesio_hosts::Env::from_process();
            match env.which("zcode") {
                Some(_) => Runner::Zcode(vec!["zcode".into()]),
                None => match ktesio_hosts::zcode_cli(&env) {
                    Some(p) => Runner::Zcode(vec!["node".into(), p.display().to_string()]),
                    None => return Err(Error::env("zcode CLI not found; set [run] cmd")),
                },
            }
        }
        "opencode" => Runner::Opencode,
        other => {
            return Err(Error::usage(format!(
                "no headless adapter for host {other:?}; set [run] cmd"
            )));
        }
    };
    Ok((r, h))
}

pub(crate) fn tier_cfg(cfg: &Config, host: &str, tier: &str) -> Tier {
    cfg.tiers
        .get(host)
        .and_then(|t| t.get(tier))
        .cloned()
        .unwrap_or_else(|| Tier::new("default", "medium"))
}

fn prompt(repo: &Repo, t: &ktesio_guard::Task, pack: &str, failure: &str) -> Result<String> {
    let mut p = format!(
        "You are doing one task in this repository, headless. Ktesio Build already gathered the context below; open other files only if the task needs them.\n\nTask {}: {}\n",
        t.id, t.goal
    );
    if !t.files.is_empty() {
        // Verify commits only these: say how another file goes in.
        p.push_str(&format!(
            "Files: {} (only these are committed: `git add` any other file the task needs)\n",
            t.files.join(", ")
        ));
    }
    if !t.check.is_empty() {
        p.push_str(&format!("Done when this passes: `{}`\n", t.check));
    }
    if !t.intent.is_empty() {
        // The runner packs free text, so check the task here even without citations.
        let intent = ktesio_context::task_intent(repo, t)?;
        let ids: Vec<String> = t
            .acs
            .iter()
            .map(|a| format!("{intent}#{}", ktesio_model::ac_bare(a)))
            .collect();
        if !ids.is_empty() {
            p.push_str(&format!("Cover these acceptance checks with tests that cite each id in a test name or comment: {}\n", ids.join(", ")));
        }
    }
    for a in &t.asms {
        if let Some(r) = repo.get(a)? {
            p.push_str(&format!("Assumed ({a}): {}\n", r.meta.title));
        }
    }
    p.push_str(
        "\nRules: change only what the task needs; keep the repo's style; add or update tests for new behaviour; run the tests before you finish. Do not commit, do not touch .ktesio/. Never install or upgrade software outside this repository (system package managers, global installs, toolchains): if a tool is missing, stop and name it.\n",
    );
    if !failure.is_empty() {
        p.push_str(&format!(
            "\nThe previous attempt failed verification. Fix this:\n{failure}\n"
        ));
    }
    p.push_str(&format!("\n--- context ---\n{pack}\n--- end ---\n\nWhen done, reply with one line: what you changed."));
    Ok(p)
}

pub struct RunArgs {
    pub target: String,
    pub host: Option<String>,
    pub dry_run: bool,
}

pub fn run(repo: &Repo, cfg: &Config, store: &mut Store, a: RunArgs) -> Result<RunOut> {
    let t0 = Instant::now();
    // Ctrl-C, SIGTERM or SIGHUP stop the run instead of ending ktb: the
    // agent's group is asked to finish and killed, nothing new starts, and
    // the state is settled before the reply (dec-ncqyzv).
    let _trap = (!a.dry_run).then(signal::Trap::set);
    // A bad verify timeout is refused before any host attempt is paid for.
    ktesio_verify::env_timeout()?;
    let slice = if a.target.starts_with("tsk-") {
        ktesio_guard::task(store, &a.target)?
            .map(|t| t.slice)
            .ok_or_else(|| Error::usage(format!("unknown task {}", a.target)))?
    } else if a.target.starts_with("slc-") {
        a.target.clone()
    } else if a.target.is_empty() {
        store
            .conn
            .query_row(
                "SELECT id FROM slices WHERE status='open' ORDER BY at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .map_err(|_| Error::usage("no open slice; run `ktb plan` first"))?
    } else {
        return Err(Error::usage(
            "ktb run takes a slice id (slc-...) or a task id (tsk-...)",
        ));
    };
    // One run per checkout: a second one would race the first over the
    // tree, the index and the same tasks. Held until the run returns; the
    // OS lets go of it however ktb exits (dec-wxpr8d). A dry run starts
    // nothing, so it needs none.
    let _run_lock = if a.dry_run {
        None
    } else {
        Some(run_lock(&repo.root)?)
    };
    // Started by a goal run: meter every attempt, start none past its cap.
    // Asked before anything is changed: a session whose goal run died gets
    // no further than this.
    let goal = if a.dry_run {
        None
    } else {
        crate::goal::from_env(store)?
    };
    // Holding the lock, this is the only run here: what an earlier one
    // listed and never took off was left by its death, and would work on
    // beside the agents started now.
    let _listing = if a.dry_run {
        None
    } else {
        let pids = repo.root.join(RUN_PIDS);
        crate::goal::end_left(&pids);
        crate::goal::reconcile(store)?;
        ktesio_guard::clear_refused(store)?;
        Some(signal::Listing::at(pids))
    };
    let all = rows(store, &slice)?;
    if all.is_empty() {
        // Run state is this checkout's; the slice's commits travel with
        // the branch, so another worktree can still say what it is.
        let why = match ktesio_model::branch_slice(&repo.root, &slice) {
            Some(b) => format!(
                "slice {slice} has no tasks in this checkout's run state; HEAD has {} of its task(s) committed ({}){}; nothing to run here",
                b.tasks.len(),
                b.tasks.join(", "),
                if b.lenses.is_empty() {
                    String::new()
                } else {
                    format!("; review lenses: {}", b.lenses.join(", "))
                }
            ),
            None => format!("slice {slice} has no tasks"),
        };
        return Err(Error::usage(why));
    }
    let (runner, host) = runner(cfg, a.host.as_deref())?;
    let only: Option<&str> = a.target.starts_with("tsk-").then_some(a.target.as_str());
    let mut out = RunOut {
        slice: slice.clone(),
        runner: runner.key().into(),
        ..Default::default()
    };
    // Read again around each attempt: killed, it can't end this run, which
    // a host may have started in a process group of its own.
    let goal_ended = |store: &Store| {
        let (run, _) = goal.as_ref()?;
        crate::goal::ended(store, run)
    };
    let mut orphaned = false;
    let mut capped = false;
    // Set when a git operation half way in this checkout ends the run.
    let mut unfinished = false;
    let mut blocked: BTreeSet<i64> = all
        .iter()
        .filter(|r| r.status == "stopped")
        .map(|r| r.idx)
        .collect();
    for row in &all {
        // Propagate stops even through tasks outside a single-task run.
        // In A -> B -> C, asking for C alone still sees a stopped A.
        let skip = row.status != "done" && row.depends.iter().any(|d| blocked.contains(d));
        if skip {
            blocked.insert(row.idx);
        }
        if only.is_some_and(|o| o != row.id) {
            continue;
        }
        if let Some(sig) = signal::caught() {
            out.interrupted = signal::name(sig);
            break;
        }
        let mut tr = TaskRun {
            id: row.id.clone(),
            goal: row.goal.clone(),
            group: row.grp,
            ..Default::default()
        };
        if row.status == "done" {
            tr.status = "done".into();
            out.tasks.push(tr);
            continue;
        }
        if capped {
            tr.status = "capped".into();
            out.tasks.push(tr);
            continue;
        }
        if skip {
            tr.status = "skipped".into();
            // A task's own stop still blocks its dependents after the upstream retry.
            if !a.dry_run {
                store
                    .conn
                    .execute(
                        "UPDATE tasks SET status='skipped' WHERE id=?1 AND status!='stopped'",
                        params![row.id],
                    )
                    .map_err(|e| Error::env(e.to_string()))?;
            }
            out.tasks.push(tr);
            continue;
        }
        let mut failure = String::new();
        loop {
            if signal::caught().is_some() {
                // Caught between attempts: none starts.
                tr.status = "interrupted".into();
                break;
            }
            // A re-plan while this run was going removed the task: nothing
            // is left to run for it, and the run goes on.
            let lookup = if a.dry_run {
                ktesio_guard::task
            } else {
                ktesio_guard::runnable_task
            };
            let Some(t) = lookup(store, &row.id)? else {
                tr.status = "removed".into();
                break;
            };
            let mut tier = tier_cfg(cfg, &host, &t.tier);
            if let Some(effort) = ktesio_guard::task_effort(&store.conn, &t.id, &t.tier)? {
                tier.effort = effort;
            }
            let pk = ktesio_context::pack(
                repo,
                cfg,
                store,
                ktesio_context::PackArgs {
                    task: t.goal.clone(),
                    files: row.files.clone(),
                    ids: t.asms.clone(),
                    tier: Some(t.tier.clone()),
                },
            )?;
            let text = prompt(repo, &t, &pk.pack, &failure)?;
            if let Some((run, cap)) = &goal {
                // At the cap, wait for the person's answer: keep lets this
                // part's session go on past it.
                let part = std::env::var("KTESIO_INTENT").unwrap_or_default();
                if let Some(why) = crate::goal::over(*cap, crate::goal::spent(store, run)?)
                    .filter(|_| !crate::cap::wait_kept(store, run, &part).unwrap_or(false))
                {
                    if signal::caught().is_some() {
                        // Ctrl-C ended the wait: interrupted, not capped.
                        tr.status = "interrupted".into();
                        break;
                    }
                    tr.status = "capped".into();
                    capped = true;
                    tr.attempts.push(Attempt {
                        tier: t.tier.clone(),
                        failure: why,
                        ..Default::default()
                    });
                    break;
                }
            }
            if !a.dry_run {
                let (records, _) = repo.load(&ktesio_model::Kind::ALL)?;
                if let Some(why) = ktesio_verify::leash_block(store, &records, &t)? {
                    tr.status = "paused".into();
                    tr.attempts.push(Attempt {
                        tier: t.tier.clone(),
                        failure: why,
                        ..Default::default()
                    });
                    blocked.insert(row.idx);
                    break;
                }
                // Not only this task's: no commit can be made here, so no
                // host is paid for work that would be mixed in.
                // Nor can a git that gives no answer say there is none.
                let when = if tr.attempts.is_empty() {
                    ktesio_verify::When::First(&t.files)
                } else {
                    ktesio_verify::When::Again
                };
                let held = match ktesio_verify::unfinished(repo, when) {
                    Ok(held) => held,
                    Err(e) => Some(format!("{NO_ANSWER}{e}")),
                };
                if let Some(why) = held {
                    unfinished = true;
                    tr.status = "paused".into();
                    tr.attempts.push(Attempt {
                        tier: t.tier.clone(),
                        failure: why.clone(),
                        ..Default::default()
                    });
                    out.stopped = why;
                    break;
                }
            }
            if a.dry_run {
                tr.status = "planned".into();
                tr.attempts.push(Attempt {
                    tier: t.tier.clone(),
                    model: tier.model.clone(),
                    effort: tier.effort.clone(),
                    failure: runner.argv(&t.tier, &tier).join(" "),
                    tokens: ktesio_model::est_tokens(&text) as u64,
                    ..Default::default()
                });
                break;
            }
            // Caught while the attempt was being prepared: none starts.
            if signal::caught().is_some() {
                tr.status = "interrupted".into();
                break;
            }
            if let Some(why) = goal_ended(store) {
                tr.status = "interrupted".into();
                out.stopped = why;
                orphaned = true;
                break;
            }
            let env = [
                ("KTESIO_TIER", t.tier.clone()),
                ("KTESIO_MODEL", tier.model.clone()),
                ("KTESIO_EFFORT", tier.effort.clone()),
                ("KTESIO_TASK", t.id.clone()),
                ("KTESIO_TASK_IDX", row.idx.to_string()),
            ];
            // Metered before it starts: an attempt killed with this process
            // stays open, and the goal run counts it as unmetered.
            let spend_row = match &goal {
                Some((run, _)) => Some(crate::goal::meter_start(store, run, &t.id)?),
                None => None,
            };
            // Usage so far goes to the spend row, so the goal run's cap
            // sees an attempt while it runs.
            let mut partial = |u: &Usage, _: u32| {
                if let Some(row) = spend_row {
                    let _ = crate::goal::meter_partial(store, row, u);
                }
                ktesio_hosts::Watch::Go
            };
            let ex = ktesio_hosts::exec_watched(
                &runner,
                &repo.root,
                &t.tier,
                &tier,
                &text,
                ktesio_hosts::Limits {
                    timeout_s: cfg.run.timeout_s,
                    stall_s: cfg.run.stall_s,
                    nests: false,
                },
                &env,
                spend_row
                    .is_some()
                    .then_some(&mut partial as ktesio_hosts::Watcher),
            );
            let usage: Usage = ex.as_ref().map(|e| e.usage.clone()).unwrap_or_default();
            if let Some(row) = spend_row {
                match &ex {
                    Ok(_) => crate::goal::settle(store, row, &usage)?,
                    Err(_) => crate::goal::settle_unstarted(store, row)?,
                }
            }
            let tokens = usage.total();
            out.tokens += tokens;
            match usage.usd {
                Some(u) => out.usd += u,
                // A host that never started cost nothing, reported or not.
                None if ex.is_ok() => out.usd_partial = true,
                None => {}
            }
            let model = if usage.model.is_empty() {
                tier.model.clone()
            } else {
                usage.model.clone()
            };
            // Its goal run died meanwhile: the next run may be at work in
            // this tree by now, and may be what ended the agent. No verify,
            // no commit, no outcome.
            if let Some(why) = goal_ended(store).filter(|_| signal::caught().is_none()) {
                tr.status = "interrupted".into();
                tr.attempts.push(Attempt {
                    tier: t.tier.clone(),
                    model,
                    effort: tier.effort.clone(),
                    ok: false,
                    tokens,
                    usd: usage.usd,
                    ms: ex.as_ref().map(|e| e.ms).unwrap_or(0),
                    failure: why.clone(),
                });
                out.stopped = why;
                orphaned = true;
                break;
            }
            // The host failed, not the model (it never started, or exited
            // with no output and no change, or its API returned an error):
            // no verify, no outcome, the task keeps its state and the run
            // stops; a quota or an outage outlasts any retry here. A host
            // that exited on a signal ktb caught too was interrupted.
            let down = match &ex {
                Err(e) => Some(format!("host unavailable: {e}")),
                Ok(e) => host_down(&runner, e),
            };
            if let Some(why) = down {
                tr.status = "unavailable".into();
                tr.attempts.push(Attempt {
                    tier: t.tier.clone(),
                    model,
                    effort: tier.effort.clone(),
                    ok: false,
                    tokens,
                    usd: usage.usd,
                    ms: ex.as_ref().map(|e| e.ms).unwrap_or(0),
                    failure: why.clone(),
                });
                // The next run would fail the same way: `status` says so.
                if ex.as_ref().is_ok_and(|e| !e.refused.is_empty()) {
                    ktesio_guard::note_refused(store, &slice, &why)?;
                }
                out.stopped = why;
                break;
            }
            let ex = ex?;
            // Interrupted: no verify and no outcome; the work stays in the
            // tree for the person who stopped it.
            let v = if ex.interrupted || (ex.host_failed && signal::caught().is_some()) {
                None
            } else {
                match ktesio_verify::verify_attempt(
                    repo,
                    cfg,
                    store,
                    Some(&host),
                    ktesio_verify::VerifyArgs {
                        task: t.id.clone(),
                        commit: true,
                        tracked: false,
                        tokens: (tokens > 0).then_some(tokens),
                        usd: usage.usd,
                        ms: Some(ex.ms),
                        model: Some(usage.model.clone()),
                        stuck: ex.stuck,
                        message: String::new(),
                        timeout: None,
                    },
                    Some(&t),
                ) {
                    Ok(v) => Some(v),
                    // A check ended by the signal: no outcome was recorded.
                    Err(_) if signal::caught().is_some() => None,
                    // A re-plan removed the task while its attempt ran:
                    // nothing to verify it against.
                    Err(_) if ktesio_guard::task(store, &t.id)?.is_none() => {
                        tr.status = "removed".into();
                        tr.attempts.push(Attempt {
                            tier: t.tier.clone(),
                            model,
                            effort: tier.effort.clone(),
                            ok: false,
                            tokens,
                            usd: usage.usd,
                            ms: ex.ms,
                            failure: REMOVED.into(),
                        });
                        break;
                    }
                    // Verify itself failed (git, the state store): the run
                    // stops with its reply, the work left in the tree.
                    Err(e) => {
                        let why = format!("verify failed: {e}");
                        tr.status = "error".into();
                        tr.attempts.push(Attempt {
                            tier: t.tier.clone(),
                            model,
                            effort: tier.effort.clone(),
                            ok: false,
                            tokens,
                            usd: usage.usd,
                            ms: ex.ms,
                            failure: why.clone(),
                        });
                        out.stopped = why;
                        break;
                    }
                }
            };
            let Some(v) = v else {
                tr.status = "interrupted".into();
                tr.attempts.push(Attempt {
                    tier: t.tier.clone(),
                    model,
                    effort: tier.effort.clone(),
                    ok: false,
                    tokens,
                    usd: usage.usd,
                    ms: ex.ms,
                    failure: format!(
                        "interrupted by {}",
                        signal::name(signal::caught().unwrap_or(signal::SIGINT))
                    ),
                });
                break;
            };
            let mut fail = v.failure.clone();
            if !ex.ok && !v.pass {
                if !ex.error.trim().is_empty() {
                    // An error the host reported says why the work never
                    // finished; the check's output follows it.
                    let why = format!("host run failed: {}", ex.error.trim());
                    fail = if fail.is_empty() {
                        why
                    } else {
                        format!("{why}\n{fail}")
                    };
                } else if fail.is_empty() {
                    fail = if ex.reply.trim().is_empty() {
                        "host run failed with no reply".to_string()
                    } else {
                        format!("host run failed: {}", ex.reply)
                    };
                }
            }
            tr.attempts.push(Attempt {
                tier: t.tier.clone(),
                model,
                effort: tier.effort.clone(),
                ok: v.pass,
                tokens,
                usd: usage.usd,
                ms: ex.ms,
                failure: fail.clone(),
            });
            match v.next.as_str() {
                "done" => {
                    // A successful retry releases later groups in this run.
                    blocked.remove(&row.idx);
                    tr.status = "done".into();
                    tr.sha = v.sha.clone();
                    tr.left_out = v.left_out.clone();
                    break;
                }
                "retry" | "escalate" => failure = fail,
                "pause" => {
                    tr.status = "paused".into();
                    blocked.insert(row.idx);
                    // The agent left a git operation half way: it would
                    // hold up every task after this one too.
                    if let Ok(Some(why)) =
                        ktesio_verify::unfinished(repo, ktesio_verify::When::Paused)
                    {
                        unfinished = true;
                        out.stopped = why;
                    }
                    break;
                }
                _ => {
                    tr.status = "stopped".into();
                    blocked.insert(row.idx);
                    break;
                }
            }
        }
        // A re-plan can also remove the task between attempts. Only a
        // task that actually ran can have work for the next one to inherit.
        if matches!(tr.status.as_str(), "stopped" | "removed") && !tr.attempts.is_empty() {
            let msg = format!("ktb: {} {}", tr.status, tr.id);
            match stash_work(&repo.root, &msg) {
                Ok(None) => {}
                Ok(Some(sha)) => {
                    if let Some((run, _)) = &goal {
                        crate::goal::note_stash(store, run, &format!("{sha} {msg}"))?;
                    }
                    tr.stash = sha;
                }
                Err(e) => {
                    out.stopped = e.to_string();
                    if let Some((run, _)) = &goal {
                        crate::goal::note_stash_error(store, run, &out.stopped)?;
                    }
                }
            }
        }
        out.tasks.push(tr);
        if let Some(sig) = signal::caught() {
            out.interrupted = signal::name(sig);
            break;
        }
        if !out.stopped.is_empty() {
            break;
        }
    }
    // A re-plan may change the slice under the run: dropping tasks (then
    // `removed`, or gone while verify ran) or adding some. What the slice
    // holds now decides whether it is done.
    let now = rows(store, &slice)?;
    let replanned = out.tasks.iter().any(|t| t.status == "removed")
        || now.iter().map(|r| &r.id).collect::<BTreeSet<_>>()
            != all.iter().map(|r| &r.id).collect::<BTreeSet<_>>();
    out.pass = out.interrupted.is_empty()
        && out.stopped.is_empty()
        && if only.is_some() {
            // A single task passes when it ran to done; a removed one didn't.
            out.tasks.iter().all(|t| t.status == "done")
        } else {
            out.tasks
                .iter()
                .all(|t| t.status == "done" || t.status == "removed")
                && !now.is_empty()
                && now.iter().all(|r| r.status == "done")
        };
    // A host failure leaves the slice open, so a bare `ktb run` and
    // `ktb status` lead back to its planned task once the host is back. So
    // does a git operation to finish first, a goal run that was killed, and
    // a hang-up: a terminal that went away, not a person who said stop
    // (dec-xpcq01).
    let waits = unfinished
        || orphaned
        || out.interrupted == signal::name(signal::SIGHUP)
        || out.tasks.iter().any(|t| t.status == "unavailable");
    let failed = !out.interrupted.is_empty()
        || !out.stopped.is_empty()
        || out
            .tasks
            .iter()
            .any(|t| !matches!(t.status.as_str(), "done" | "removed" | "unavailable"));
    let status = if out.pass {
        Some("done")
    } else if waits {
        Some("open")
    } else if failed || !replanned {
        Some("stopped")
    } else {
        // Only tasks a re-plan added are left: the slice stays open for
        // the next run.
        None
    };
    if let Some(status) = status.filter(|_| !a.dry_run && only.is_none()) {
        // A run never reopens a closed slice. After a re-plan it changes
        // only a slice still open, so it keeps the status the re-plan and
        // verify set (dec-yq0md3).
        let sql = if replanned {
            "UPDATE slices SET status=?2 WHERE id=?1 AND status='open'"
        } else {
            "UPDATE slices SET status=?2 WHERE id=?1 AND status!='closed'"
        };
        let set = store
            .conn
            .execute(sql, params![slice, status])
            .map_err(|e| Error::env(e.to_string()))?;
        if set > 0 && status == "stopped" {
            ktesio_guard::note_stopped(store, &slice)?;
        }
    }
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

/// How `stopped` starts when the host's CLI refused ktb's flags.
const REFUSED: &str = "host refused: ";

/// Why nothing more may start on this host, when a call to it failed for
/// the host's sake (dec-y7ng4d) and not because ktb was told to stop.
pub(crate) fn host_down(runner: &Runner, ex: &ktesio_hosts::ExecOut) -> Option<String> {
    if !ex.host_failed || ex.interrupted || signal::caught().is_some() {
        return None;
    }
    if !ex.refused.is_empty() {
        return Some(format!(
            "{REFUSED}the {} CLI does not take the command line of ktb {}: {}. `ktb doctor` shows its version; update the CLI or ktb",
            runner.key(),
            env!("CARGO_PKG_VERSION"),
            ex.refused.trim_end_matches('.')
        ));
    }
    let why = [ex.error.trim(), ex.reply.trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("it exited with no reply");
    Some(format!("host unavailable: {why}"))
}

const STASH_FAILED: &str = "could not confirm stash";

/// Only a clean tree returns None. A failed push can already have made a
/// stash, and a failed lookup tells us nothing about the remaining edits.
pub(crate) fn stash_work(root: &std::path::Path, msg: &str) -> Result<Option<String>> {
    save_work(root, msg).map_err(|e| Error::env(format!(
        "{STASH_FAILED} for `{msg}`: {e}. Check `git status` and `git stash list`, then secure the edits before running again."
    )))
}

fn save_work(root: &std::path::Path, msg: &str) -> Result<Option<String>> {
    // Match push -u's paths. Don't infer a clean tree from Git's translated output.
    let clean = || {
        git(
            root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=normal",
                "--",
                ".",
                ":(exclude).ktesio",
            ],
        )
        .map(|s| s.is_empty())
    };
    if clean()? {
        return Ok(None);
    }
    let full_sha = |s: &str| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit());
    let old = ktesio_model::git_find(root, &["rev-parse", "-q", "--verify", "refs/stash"])?;
    let old = old.as_deref().map(str::trim);
    if old.is_some_and(|s| !full_sha(s)) {
        return Err(Error::env(
            "git rev-parse did not identify the previous stash",
        ));
    }
    let push = git_write(
        root,
        &[
            "stash",
            "push",
            "-u",
            "-m",
            msg,
            "--",
            ".",
            ":(exclude).ktesio",
        ],
    )?;
    if !push.contains(msg) {
        return Err(Error::env("git stash push did not report this save"));
    }
    let top = git(root, &["stash", "list", "-1", "--format=%H %s"])?;
    let (sha, subject) = top.trim().split_once(' ').unwrap_or_default();
    if !full_sha(sha)
        || old == Some(sha)
        || subject.contains('\n')
        || !subject.ends_with(&format!(": {msg}"))
    {
        return Err(Error::env(
            "git stash list did not identify a new matching stash",
        ));
    }
    // A stale list can match the message from a save below the previous tip.
    if git(root, &["rev-parse", "--verify", "refs/stash"])?.trim() != sha {
        return Err(Error::env("git stash list disagrees with refs/stash"));
    }
    if !clean()? {
        return Err(Error::env(
            "git status still reports changes after git stash push",
        ));
    }
    Ok(Some(sha.to_string()))
}

/// Why a task is `removed`: a re-plan dropped it while the run went on.
const REMOVED: &str = "removed by a re-plan";

/// Opens `stopped` when git could not say whether an operation is
/// unfinished here.
const NO_ANSWER: &str = "no agent was started: ";

/// Where the run lock lives: beside the state it guards.
const RUN_LOCK: &str = ".ktesio/cache/run.lock";

/// Where a run lists the agents and checks it starts, while they run.
const RUN_PIDS: &str = ".ktesio/cache/run.pids";

/// End what a killed `ktb run` left on its list, unless one runs here now:
/// then the list is that one's.
pub(crate) fn end_left_by_run(root: &std::path::Path) {
    if let Ok(Some(_lock)) =
        ktesio_model::lock_file(&root.join(RUN_LOCK), std::time::Duration::ZERO)
    {
        crate::goal::end_left(&root.join(RUN_PIDS));
    }
}

/// Take the checkout's run lock at once, or say who holds it.
fn run_lock(root: &std::path::Path) -> Result<ktesio_model::FileLock> {
    let p = root.join(RUN_LOCK);
    match ktesio_model::lock_file(&p, std::time::Duration::ZERO) {
        Ok(Some(l)) => Ok(l),
        Ok(None) => {
            let who =
                ktesio_model::lock_holder(&p).map_or(String::new(), |pid| format!(" (pid {pid})"));
            Err(Error::env(format!(
                "another `ktb run`{who} is running in this checkout ({RUN_LOCK}); wait for it to finish or stop it, or run from another worktree"
            )))
        }
        Err(e) => Err(Error::env(format!("{RUN_LOCK}: {e}"))),
    }
}

pub fn human(o: &RunOut) -> String {
    let mut s = String::new();
    for t in &o.tasks {
        // A dry run's attempt never ran: its tier, with no pass or fail.
        let ran = t.status != "planned";
        let tiers: Vec<String> = t
            .attempts
            .iter()
            .map(|a| format!("{}{}", a.tier, if a.ok || !ran { "" } else { "✗" }))
            .collect();
        let sha = if t.sha.is_empty() {
            String::new()
        } else {
            format!(" {}", &t.sha[..t.sha.len().min(10)])
        };
        s.push_str(&format!(
            "g{} {} {:<8} [{}]{sha}  {}\n",
            t.group,
            t.id,
            t.status,
            tiers.join(" "),
            t.goal.lines().next().unwrap_or("")
        ));
        if let Some(a) = t
            .attempts
            .last()
            .filter(|a| !a.ok && !a.failure.is_empty() && t.status != "planned")
        {
            for l in a.failure.lines().take(6) {
                s.push_str(&format!("    {l}\n"));
            }
        } else if t.status == "removed" {
            s.push_str(&format!("    {REMOVED}\n"));
        }
        if !t.stash.is_empty() {
            s.push_str(&format!("    restore with `git stash apply {}`\n", t.stash));
        }
    }
    let usd = if o.usd_partial && o.usd == 0.0 {
        "cost not reported".to_string()
    } else {
        format!("${:.3}{}", o.usd, if o.usd_partial { "+" } else { "" })
    };
    if !o.interrupted.is_empty() {
        s.push_str(&format!("interrupted by {}\n", o.interrupted));
    }
    if o.stopped.starts_with(REFUSED) {
        s.push_str("run stopped: running it again fails the same way until the host's CLI and ktb fit each other\n");
    } else if o.tasks.iter().any(|t| t.status == "unavailable") {
        s.push_str("run stopped: the host failed; the task is left to run again later\n");
    } else if o.stopped.starts_with("verify failed: ") {
        s.push_str("run stopped: verify failed\n");
    } else if o.stopped.starts_with(NO_ANSWER) {
        s.push_str("run stopped: git gave no answer in this checkout\n");
    } else if o.stopped.starts_with(STASH_FAILED)
        || (!o.stopped.is_empty() && o.tasks.iter().any(|t| t.status == "interrupted"))
    {
        s.push_str(&format!("run stopped: {}\n", o.stopped));
    } else if !o.stopped.is_empty() {
        s.push_str(
            "run stopped: a git operation in this checkout must be finished first; no other task was started\n",
        );
    }
    s.push_str(&format!(
        "{} · {} · {} tokens · {usd} · {:.1} s\n",
        if o.pass { "pass" } else { "not all done" },
        o.runner,
        o.tokens,
        o.ms as f64 / 1000.0
    ));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use ktesio_hosts::Host;

    /// `headless()` is kept by hand: a host that gains an adapter in
    /// `runner` must be listed there, and one listed must have an adapter.
    #[test]
    fn headless_lists_exactly_the_hosts_with_an_adapter() {
        for h in Host::ALL {
            // A host without an adapter is a usage error; one with an
            // adapter is a runner, or an environment error (CLI not found).
            let adapter = !matches!(
                runner(&Config::default(), Some(h.key())),
                Err(Error::Usage(_))
            );
            assert_eq!(headless(h.key()), adapter, "{}", h.key());
        }
    }
}
