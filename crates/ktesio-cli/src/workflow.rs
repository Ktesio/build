//! Boundary between the unprivileged planner and an operator-owned runner.
//! The operator controls the environment, approval directory, tool access and
//! process isolation. No command, credential or executable comes from the plan.
pub(crate) mod pricing;
mod progress;
use crate::work_items::Queue;
use ktesio_model::{Error, FileLock, Kind, Repo, Result, lock_file, stays_in_repo};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn lock(repo: &Repo) -> Result<FileLock> {
    let p = ".ktesio/cache/workflow.lock";
    stays_in_repo(&repo.root, p)?;
    lock_file(&repo.root.join(p), Duration::ZERO)?
        .ok_or_else(|| Error::usage("another workflow action is in progress; wait for its receipt"))
}
pub(crate) fn control(repo: &Repo) -> Result<PathBuf> {
    let path = std::env::var_os("KTESIO_CONTROL_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            Error::usage(
                "planning and review only; hand off to a controlled runner with KTESIO_CONTROL_DIR",
            )
        })?;
    if !path.is_absolute() || path.canonicalize()?.starts_with(repo.root.canonicalize()?) {
        return Err(Error::usage(
            "control directory must be absolute and outside the checkout",
        ));
    }
    Ok(path.canonicalize()?)
}

struct Exchange(PathBuf);
impl Drop for Exchange {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn exchange(dir: &Path) -> Result<(Exchange, File)> {
    let p = dir.join(ktesio_model::new_id("io"));
    let file = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&p)?;
    Ok((Exchange(p), file))
}

/// Bound both waiting and the reply. A dropped reply is never success.
pub fn invoke(repo: &Repo, verb: &str, input: &Value, seconds: u64) -> Result<Value> {
    let dir = control(repo)?;
    let runner = dir.join(if cfg!(windows) {
        "runner.exe"
    } else {
        "runner"
    });
    if !runner.canonicalize()?.starts_with(&dir) {
        return Err(Error::usage(
            "runner must live inside the control directory",
        ));
    }
    let (_in, mut request) = exchange(&dir)?;
    let (_out, mut reply) = exchange(&dir)?;
    request.write_all(input.to_string().as_bytes())?;
    request.rewind()?;
    let mut cmd = Command::new(runner);
    cmd.arg(verb)
        .current_dir(&dir)
        .stdin(request)
        .stdout(reply.try_clone()?)
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(Error::env(
                    "runner failed; inspect the operation before retrying",
                ));
            }
            break;
        }
        if start.elapsed() >= Duration::from_secs(seconds) || reply.metadata()?.len() > 65536 {
            #[cfg(unix)]
            ktesio_model::signal::kill(-(child.id() as i32), 9);
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::env(
                "runner exceeded its time or response limit; reconcile before retrying",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if reply.metadata()?.len() > 65536 {
        return Err(Error::env("oversize runner response"));
    }
    reply.rewind()?;
    serde_json::from_reader(reply.take(65536))
        .map_err(|_| Error::env("invalid runner response; reconcile before retrying"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    id: String,
    snapshot: Value,
    action: String,
    target: String,
    reason: String,
    expires: u64,
    seconds: u64,
    tokens: u64,
    limit: u64,
    reserve: u64,
    #[serde(default)]
    independent: bool,
    #[serde(default)]
    deployment: Option<Deployment>,
    #[serde(default)]
    research: Option<Research>,
    #[serde(default)]
    review: Option<progress::Review>,
    #[serde(default)]
    readiness: Option<Readiness>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Deployment {
    environment: String,
    method: String,
    effect: String,
    rollback: String,
    approval: String,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Research {
    decision: String,
    check: String,
    stop: String,
}

// Both scopes include descendants. Compare components until one prefix
// ends or a recursive wildcard can consume the rest of the other prefix.
fn scopes_overlap(a: &str, b: &str) -> bool {
    fn parts(path: &str) -> impl Iterator<Item = &str> {
        path.split('/').filter(|s| !s.is_empty() && *s != ".")
    }
    for (x, y) in parts(a).zip(parts(b)) {
        if x == "**" || y == "**" {
            return true;
        }
        let matches = match (x.split_once('*'), y.split_once('*')) {
            // The fixed prefixes and suffixes must agree. Any intervening
            // literal fragments can be concatenated inside the wildcards.
            (Some((px, tx)), Some((py, ty))) => {
                let sx = tx.rsplit('*').next().unwrap();
                let sy = ty.rsplit('*').next().unwrap();
                (px.starts_with(py) || py.starts_with(px)) && (sx.ends_with(sy) || sy.ends_with(sx))
            }
            (Some(_), None) => ktesio_model::path_matches(x, y),
            (None, Some(_)) => ktesio_model::path_matches(y, x),
            (None, None) => x == y,
        };
        if !matches {
            return false;
        }
    }
    true
}

fn snapshot(repo: &Repo, store: &ktesio_store::Store, id: &str, q: &Queue) -> Result<Value> {
    let task = ktesio_guard::task(store, id)?
        .ok_or_else(|| Error::usage("unknown task; re-plan in the active checkout"))?;
    let (records, invalid) = repo.load(&Kind::ALL)?;
    if !invalid.is_empty() {
        return Err(Error::usage("invalid project records; run ktb check --all"));
    }
    let superseded: std::collections::BTreeSet<_> =
        records.iter().flat_map(|r| &r.meta.supersedes).collect();
    let Some(intent) = records.iter().find(|r| {
        !task.intent.is_empty()
            && r.meta.id == task.intent
            && r.meta.kind == Kind::Intent
            && !superseded.contains(&task.intent)
    }) else {
        return Err(Error::usage(
            "missing or superseded goal; sync and re-plan before acting",
        ));
    };
    let mut inputs = Vec::new();
    let mut blockers = Vec::new();
    let mut questions = ktesio_guard::pending(store, &task.slice)?
        .into_iter()
        .map(|call| json!(call))
        .collect::<Vec<_>>();
    let aliases = ktesio_model::status_aliases(&records, &task.intent);
    let changes = ktesio_verify::changes(repo)?;
    for r in &records {
        let q = &r.meta;
        if superseded.contains(&q.id) {
            continue;
        }
        inputs.push(q.id.as_str());
        if q.kind != Kind::Question {
            continue;
        }
        let linked = q.links.iter().any(|link| {
            link.split_once(':')
                .is_some_and(|(_, id)| aliases.iter().any(|a| a == id))
        }) || intent
            .meta
            .links
            .iter()
            .any(|link| link.split_once(':').is_some_and(|(_, id)| id == q.id));
        let (reason, path) = if linked {
            ("intent", None)
        } else if q.links.is_empty() && q.paths.is_empty() {
            ("global", None)
        } else if let Some(path) = task
            .files
            .iter()
            .find(|file| {
                let name = file.trim_start_matches("./");
                let concrete = !name.contains('*')
                    && stays_in_repo(&repo.root, name).is_ok()
                    && repo
                        .root
                        .join(name)
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file());
                q.paths.iter().any(|p| {
                    if concrete {
                        ktesio_model::path_matches(p.trim_start_matches("./"), name)
                    } else {
                        scopes_overlap(p, name)
                    }
                })
            })
            .or_else(|| {
                changes
                    .dirty
                    .iter()
                    .filter(|file| {
                        q.paths
                            .iter()
                            .any(|p| ktesio_model::path_matches(p.trim_start_matches("./"), file))
                    })
                    .min()
            })
        {
            ("path", Some(path))
        } else {
            continue;
        };
        blockers.push(q.id.clone());
        questions.push(json!({"id":q.id,"title":q.title,"reason":reason,"path":path}));
    }
    inputs.sort();
    let changes = changes.files;
    let mut changed = Vec::new();
    let mut path_reviews = Vec::new();
    // Verification omits build debris. A link there still needs review.
    for name in ktesio_model::untracked(&repo.root)? {
        if changes.binary_search(&name).is_err() {
            let path = repo.root.join(&name);
            if path.symlink_metadata()?.is_symlink() {
                let target = fs::read_link(path)?;
                path_reviews
                    .push(json!({"path":name,"kind":"symlink","target":target.to_string_lossy()}));
            }
        }
    }
    for name in &changes {
        // Check the parent first. Never follow the final link, even to
        // decide whether its referent exists.
        let rel = Path::new(name);
        if let Some(parent) = rel
            .parent()
            .and_then(Path::to_str)
            .filter(|v| !v.is_empty())
        {
            stays_in_repo(&repo.root, parent)?;
        }
        let p = repo.root.join(rel);
        let object = match p.symlink_metadata() {
            Ok(m) if m.is_symlink() => {
                let target = fs::read_link(&p)?;
                path_reviews
                    .push(json!({"path": name,"kind":"symlink","target":target.to_string_lossy()}));
                "symlink".into()
            }
            Ok(m) if m.is_file() => {
                stays_in_repo(&repo.root, name)?;
                ktesio_model::git(&repo.root, &["hash-object", "--no-filters", "--", name])?
            }
            Ok(_) => {
                path_reviews.push(json!({"path":name,"kind":"submodule_or_special"}));
                "special".into()
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "deleted".into(),
            Err(e) => return Err(e.into()),
        };
        changed.push((name, object.trim().to_owned()));
    }
    let head = ktesio_model::resolve_head(&repo.root)?.unwrap_or_default();
    // A staged blob can change independently of the working copy.
    let staged = ktesio_model::git(
        &repo.root,
        &[
            "diff",
            "--cached",
            "--raw",
            "-z",
            "--no-renames",
            "--no-abbrev",
            "--no-ext-diff",
        ],
    )?;
    // A staged link can be absent or a regular file in the worktree.
    // With renames disabled each header has exactly one raw pathname.
    let unstaged = ktesio_model::git(
        &repo.root,
        &[
            "diff",
            "--raw",
            "-z",
            "--no-renames",
            "--no-abbrev",
            "--no-ext-diff",
        ],
    )?;
    for (kind, diff) in [("index", &staged), ("worktree", &unstaged)] {
        let mut fields = diff.split_terminator('\0');
        while let Some(header) = fields.next() {
            let path = fields
                .next()
                .ok_or_else(|| Error::usage("missing staged path"))?;
            let mut modes = header.trim_start_matches(':').split_whitespace().take(2);
            if let Some(mode) = modes.find(|m| matches!(*m, "120000" | "160000")) {
                path_reviews.push(json!({"kind":kind,"path":path,"mode":mode}));
            }
        }
    }
    let branch = ktesio_model::read_branch_native(&repo.root);
    let receipt = ktesio_verify::verification_status(repo, id)?;
    let progress = progress::snapshot(repo, store, &task, &intent.body, &aliases)?;
    Ok(
        json!({"root":repo.root.canonicalize()?,"head":head,"branch":branch,"task":task,"records":inputs,"changed":changed,"path_reviews":path_reviews,"staged":staged,"questions":questions,"progress":progress,"blockers":blockers,"tracker":q.summary(),"link":q.link_for(&task.intent),"verification":receipt}),
    )
}

fn required(values: &[&str]) -> Result<()> {
    if values.iter().any(|v| v.trim().is_empty()) {
        return Err(Error::usage("approval details cannot be empty"));
    }
    Ok(())
}

fn receipt(repo: &Repo, id: &str) -> Result<Value> {
    required(&[id])?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(Error::usage("expected an action ID"));
    }
    let file = control(repo)?.join(format!("action-{id}.json"));
    let v: Value = serde_json::from_slice(&fs::read(file)?)
        .map_err(|_| Error::env("incomplete action receipt; inspect with the operator"))?;
    if v["request"]["snapshot"]["root"] != json!(repo.root.canonicalize()?)
        || v["request"]["id"] != id
    {
        return Err(Error::usage(
            "receipt belongs to another action or checkout",
        ));
    }
    Ok(v)
}

// Facts supplied by the isolated operator. No credentials enter a grant.
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Readiness {
    revision: String,
    configuration: String,
    operator: String,
    reviewer: String,
    permissions: bool,
    network: bool,
    dns: bool,
    credentials_until: u64,
    first_failure: String,
    cleanup_authorized: bool,
    run_s: u64,
    cleanup_s: u64,
    expected_usd_micro: u64,
    cleanup_usd_micro: u64,
    ceiling_usd_micro: u64,
}

fn readiness(g: &Grant, s: &Value, action: &str, target: &str, at: u64) -> Value {
    let mut missing = Vec::new();
    if g.action != action
        || g.target != target
        || g.snapshot != *s
        || g.expires <= at
        || g.id.is_empty()
        || !g.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || g.reason.trim().is_empty()
        || target.trim().is_empty()
        || g.tokens == 0
        || g.seconds == 0
    {
        missing.push("current approval");
    }
    let live = match (action, &g.deployment) {
        ("merge" | "publish", Some(d))
            if d.method == "no-deployment" && d.environment == target =>
        {
            false
        }
        ("merge" | "publish" | "deploy" | "deploy-local", Some(d))
            if d.environment == target
                && d.method
                    == if action == "deploy-local" {
                        "explicit-local-request"
                    } else {
                        "pipeline"
                    } =>
        {
            true
        }
        _ => {
            missing.push("deployment assessment");
            true
        }
    };
    if let Some(d) = &g.deployment
        && required(&[&d.effect, &d.rollback, &d.approval]).is_err()
    {
        missing.push("effect, rollback and authority")
    }
    if s["progress"]["cost_blocked"] == true {
        missing.push("outcome budget");
    }
    if live {
        if let Some(r) = &g.readiness {
            if r.revision.is_empty() || r.revision != s["head"] {
                missing.push("revision")
            }
            if r.configuration.trim().is_empty() {
                missing.push("configuration")
            }
            if r.operator.trim().is_empty()
                || r.reviewer.trim().is_empty()
                || r.operator.trim() == r.reviewer.trim()
            {
                missing.push("operator and independent reviewer")
            }
            if !r.permissions {
                missing.push("permissions")
            }
            if !r.network {
                missing.push("network")
            }
            if !r.dns {
                missing.push("DNS")
            }
            if r.first_failure.trim().is_empty() {
                missing.push("first failure diagnostic")
            }
            if !r.cleanup_authorized || r.cleanup_s == 0 {
                missing.push("cleanup authority and reserve")
            }
            let max = g.seconds.min(g.expires.saturating_sub(at));
            if r.run_s == 0 || r.run_s.checked_add(r.cleanup_s).is_none_or(|v| v > max) {
                missing.push("run and cleanup time")
            }
            if r.credentials_until.saturating_sub(at) < max {
                missing.push("credential lifetime")
            }
            let costs = &s["progress"]["costs"];
            if !costs["limit_usd_micro"].is_null()
                && (costs["next_usd_micro"].as_u64().unwrap_or(0) < r.expected_usd_micro
                    || costs["cleanup_usd_micro"].as_u64().unwrap_or(0) < r.cleanup_usd_micro)
            {
                missing.push("outcome projection and cleanup reserve");
            }
            if r.expected_usd_micro
                .checked_add(r.cleanup_usd_micro)
                .is_none_or(|v| v > r.ceiling_usd_micro)
            {
                missing.push("cost including cleanup")
            }
        } else {
            missing.push("readiness evidence")
        }
    }
    json!({"live":live,"ready":missing.is_empty(),"missing":missing,"authorizes_execution":false})
}

fn approval(dir: &Path) -> Result<Grant> {
    serde_json::from_slice(&fs::read(dir.join("approval.json"))?)
        .map_err(|e| Error::usage(format!("invalid approval: {e}")))
}

fn execute(
    repo: &Repo,
    store: &ktesio_store::Store,
    q: &mut Queue,
    snapshot: Value,
    action: &str,
    target: &str,
) -> Result<Value> {
    let dir = control(repo)?;
    let _runner_lock =
        lock_file(&dir.join("lock"), Duration::ZERO)?.ok_or_else(|| Error::usage("runner busy"))?;
    // A replacement grant alone cannot resolve a dropped reply. Keep the
    // operator's marker across crashes, even if a different task is next.
    let pending = dir.join("pending-action");
    if pending.try_exists()? {
        return Err(Error::usage(format!(
            "outcome unresolved. Inspect ktb workflow status {} and reconcile with the operator",
            fs::read_to_string(&pending)?
        )));
    }
    let g = approval(&dir)?;
    let task = snapshot["task"]["id"].as_str().unwrap();
    let t = ktesio_guard::runnable_task(store, task)?
        .ok_or_else(|| Error::usage("task no longer active"))?;
    required(&[&g.reason, &g.id, target])?;
    if !g.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || g.snapshot != snapshot
        || g.action != action
        || g.target != target
        || g.expires <= now()
        || g.seconds == 0
        || g.tokens == 0
    {
        return Err(Error::usage(
            "stale, expired or out-of-scope approval; inspect the task again",
        ));
    }
    if snapshot["path_reviews"] != json!([]) {
        return Err(Error::usage(
            "review changed links or submodules in workflow inspect path_reviews with the operator; reconcile them and inspect again before execution",
        ));
    }
    if snapshot["blockers"] != json!([])
        || matches!(
            snapshot["verification"]["state"].as_str(),
            Some("running" | "unknown")
        )
    {
        return Err(Error::usage(
            "resolve open questions or interrupted verification before execution",
        ));
    }
    let local = matches!(action, "edit" | "research" | "verify");
    let release = matches!(
        action,
        "merge" | "publish" | "deploy" | "deploy-local" | "rollback" | "confirm" | "complete"
    );
    if !local && !release && !matches!(action, "exception" | "plan") {
        return Err(Error::usage("unknown workflow action"));
    }
    if !q.pending.is_empty() && !(local && g.independent) {
        return Err(Error::usage(
            "tracker pending; sync first or obtain approval for independent reversible work",
        ));
    }
    if !local || !g.independent {
        if action != "plan" && !q.linked(&t.intent) {
            return Err(Error::usage(
                "sync or bind the approved plan before dependent work",
            ));
        }
        q.check_link(repo, &t.intent)?;
    }
    if release
        && (t.status != "done"
            || snapshot["verification"]["pass"] != true
            || snapshot["verification"]["sha"] != snapshot["head"]
            || snapshot["head"] == ""
            || snapshot["changed"] != json!([]))
    {
        return Err(Error::usage(
            "release needs a clean checkout at the verified commit",
        ));
    }
    if matches!(
        action,
        "merge" | "publish" | "deploy" | "deploy-local" | "rollback"
    ) {
        let d = g.deployment.as_ref().ok_or_else(|| {
            Error::usage("explicit deployment assessment required, including merges and releases")
        })?;
        required(&[&d.environment, &d.effect, &d.rollback, &d.approval])?;
        if d.environment != target {
            return Err(Error::usage(
                "deployment environment must match the approved target",
            ));
        }
        let valid = match action {
            "deploy-local" => d.method == "explicit-local-request",
            "merge" | "publish" => matches!(d.method.as_str(), "pipeline" | "no-deployment"),
            _ => d.method == "pipeline",
        };
        if !valid {
            return Err(Error::usage(
                "use an approved infrastructure pipeline; local deployment needs an explicit request",
            ));
        }
    }
    if action == "research" {
        let r = g.research.as_ref().ok_or_else(|| {
            Error::usage("research requires a decision, cheapest check and stop condition")
        })?;
        required(&[&r.decision, &r.check, &r.stop])?;
    }
    if release
        && !q.confirmed(
            &t.intent,
            &["verified", "merged", "published", "confirmed", "changed"],
        )
    {
        return Err(Error::usage(
            "sync the verified work item before publication",
        ));
    }
    progress::guard(&snapshot, action, g.review.as_ref())?;
    let ledger = snapshot["progress"]["ledger"].as_str().unwrap();
    // Older versions spent against the then-current ID. Sum all buckets
    // but write only the original one, so an upgrade cannot reset spend.
    let budget = dir.join(format!("spent-{ledger}"));
    let (mut original, mut spent) = (0u64, 0u64);
    for alias in snapshot["progress"]["aliases"].as_array().unwrap() {
        let key = alias.as_str().unwrap();
        let amount = match fs::read_to_string(dir.join(format!("spent-{key}"))) {
            Ok(v) => v
                .parse::<u64>()
                .map_err(|_| Error::env("invalid spend ledger"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e.into()),
        };
        if key == ledger {
            original = amount;
        }
        spent = spent
            .checked_add(amount)
            .ok_or_else(|| Error::usage("budget overflow"))?;
    }
    let next = spent
        .checked_add(g.tokens)
        .ok_or_else(|| Error::usage("budget overflow"))?;
    if next > g.limit || (!release && action != "verify" && g.limit - next < g.reserve) {
        return Err(Error::usage(
            "budget exhausted; preserve verification reserve and request a specific extension",
        ));
    }
    if matches!(action, "deploy" | "deploy-local" | "merge" | "publish") {
        let check = readiness(&g, &snapshot, action, target, now());
        if check["ready"] != true {
            return Err(Error::usage(format!("not ready: {}", check["missing"])));
        }
    }
    let receipt = dir.join(format!("action-{}.json", g.id));
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .open(&receipt)
        .map_err(|_| {
            Error::usage("approval consumed or unavailable; inspect the previous operation")
        })?;
    let input = json!({"id":g.id,"snapshot":snapshot,"action":action,"target":target,"reason":g.reason,"seconds":g.seconds,"tokens":g.tokens,"deployment":g.deployment,"research":g.research,"review":g.review,"readiness":g.readiness});
    file.write_all(
        json!({"state":"pending","request":input})
            .to_string()
            .as_bytes(),
    )?;
    file.sync_all()?;
    ktesio_model::write_atomic(&pending, g.id.as_bytes())?;
    ktesio_model::write_atomic(&budget, (original + g.tokens).to_string().as_bytes())?;
    let at = now();
    if matches!(action, "deploy" | "deploy-local" | "merge" | "publish")
        && readiness(&g, &snapshot, action, target, at)["ready"] != true
    {
        return Err(Error::usage(
            "readiness expired before dispatch. Reconcile the pending approval",
        ));
    }
    let timeout = g.seconds.min(g.expires.saturating_sub(at));
    if timeout == 0 {
        return Err(Error::usage("approval expired before dispatch"));
    }
    progress::guard(&snapshot, action, g.review.as_ref())?;
    // The operator repeats inspection before doing any work. Preserve the
    // approved snapshot until the runner returns, including on runner error.
    let response = invoke(repo, "execute", &input, timeout);
    if !snapshot["progress"]["costs"]["limit_usd_micro"].is_null() {
        ktesio_model::write_atomic(
            &dir.join(format!("metered-{ledger}.json")),
            json!(g.id).to_string().as_bytes(),
        )?;
    }
    let record = |kind| -> Result<()> {
        if let Some(parent) = snapshot["progress"]["parent"].as_str() {
            ktesio_model::outcome::observe(
                repo,
                parent,
                ktesio_model::outcome::Event::new(task, kind, &format!("action-{}", g.id)),
            )?;
        }
        Ok(())
    };
    let attempted = matches!(
        action,
        "deploy" | "deploy-local" | "merge" | "publish" | "edit"
    );
    let result = match response {
        Ok(v) => v,
        Err(e) => {
            if attempted && let Err(other) = record(ktesio_model::outcome::Kind::Unconfirmed) {
                return Err(Error::env(format!(
                    "{e}. Reconcile the outcome observation: {other}"
                )));
            }
            return Err(e);
        }
    };
    let matched = result["id"] == g.id && result["action"] == action && result["target"] == target;
    if !matched
        || result["ok"] != true
        || result["evidence"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    {
        if attempted {
            record(if matched && result["ok"] == false {
                ktesio_model::outcome::Kind::Attempt
            } else {
                ktesio_model::outcome::Kind::Unconfirmed
            })?;
        }
        return Err(Error::usage(
            "missing runner evidence; inspect the pending operation",
        ));
    }
    if action == "verify" {
        let evidence = ktesio_verify::verification_status(repo, task)?;
        if evidence["pass"] != true
            || evidence["sha"] == ""
            || evidence["id"] == snapshot["verification"]["id"]
            || evidence["sha"] != ktesio_model::resolve_head(&repo.root)?.unwrap_or_default()
        {
            return Err(Error::usage(
                "runner did not produce a new successful verification for this revision",
            ));
        }
    }
    // A best-effort local observation must never strand a successful
    // external operation or interfere with the protected tracker receipt.
    let mut observation_error = None;
    if action == "merge" {
        progress::merged(&dir, repo, ledger, &g.id)?;
        observation_error = record(ktesio_model::outcome::Kind::Merge)
            .err()
            .map(|e| e.to_string());
    }
    let event = match action {
        "plan" => "planned",
        "edit" => "started",
        "verify" => "verified",
        "merge" => "merged",
        "publish" => "published",
        "confirm" => "confirmed",
        "complete" => "closed",
        _ => "changed",
    };
    q.enqueue(repo, &t.intent, event, result["evidence"].as_str().unwrap())?;
    let sync_error = if q.pending.is_empty() {
        None
    } else {
        q.sync(repo).err().map(|e| e.to_string())
    };
    let state = if event == "closed" && !q.pending.is_empty() {
        "completion-pending"
    } else {
        event
    };
    let mut out = json!({"state":state,"receipt":result,"spent":next,"remaining":g.limit-next,"tracker":q.summary(),"sync_error":sync_error});
    if let Some(e) = observation_error {
        out["observation_error"] = json!(e);
    }
    ktesio_model::write_atomic(
        &receipt,
        json!({"request":input,"outcome":out})
            .to_string()
            .as_bytes(),
    )?;
    fs::remove_file(pending)?;
    Ok(out)
}

pub fn command(cwd: &Path, args: &[String], json: bool) -> Result<u8> {
    let (repo, cfg, mut store) = crate::open(cwd)?;
    if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "focus" | "close"))
    {
        use ktesio_model::outcome;
        match args {
            [verb] if verb == "focus" => {}
            [verb, id] if verb == "focus" => {
                let (intents, invalid) = repo.load(&[Kind::Intent])?;
                let parent = intents
                    .iter()
                    .find(|r| r.meta.id == *id)
                    .filter(|_| {
                        invalid.is_empty()
                            && !intents.iter().any(|r| r.meta.supersedes.contains(id))
                    })
                    .ok_or_else(|| Error::usage("focus requires a current intent"))?;
                let aliases = ktesio_model::status_aliases(&intents, id);
                let start = progress::first_plan(&store, &aliases)?.unwrap_or_else(now);
                outcome::focus(&repo, &aliases, parent.body.trim(), start)?;
            }
            [verb, id, evidence] if verb == "close" => outcome::close(&repo, id, evidence)?,
            _ => return Err(Error::usage("see ktb workflow --help")),
        }
        let view = if let Some(o) = outcome::active(&repo)? {
            let end = o.events.len();
            json!({"parent":o.parent,"started_at":o.started_at,"condition":o.condition,
                "closure_log":o.closure_log,"shared":o.summary()?,"last_review":o.decisions.last(),
                "recent":&o.events[end.saturating_sub(20)..],"model_usage":pricing::summary(&o.usage)})
        } else {
            Value::Null
        };
        let v = json!({"outcome":view});
        crate::emit(json, &v, || format!("{v:#}\n"))?;
        return Ok(0);
    }
    if let [verb, id] = args
        && verb == "status"
    {
        let v = receipt(&repo, id)?;
        crate::emit(json, &v, || format!("{v:#}\n"))?;
        return Ok(0);
    }
    if let [verb, task] = args
        && verb == "attempts"
    {
        let v = ktesio_verify::verification_history(&repo, task)?;
        crate::emit(json, &v, || format!("{v:#}\n"))?;
        return Ok(0);
    }
    let _lock = if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "inspect" | "progress" | "readiness"))
    {
        None
    } else {
        Some(lock(&repo)?)
    };
    let mut q = Queue::load(&repo)?;
    let Some(task) = args.get(1) else {
        return Err(Error::usage("see ktb workflow --help"));
    };
    ktesio_index::sync(&repo, &cfg, &mut store, false).map_err(|e| Error::env(e.to_string()))?;
    if let [verb, target, action, id] = args
        && verb == "review"
    {
        use ktesio_model::outcome;
        let scope = match action.as_str() {
            "verify" | "run" => {
                let t = ktesio_guard::runnable_task(&store, target)?;
                if t.is_none()
                    && (action == "run"
                        || (target.starts_with("tsk-")
                            && ktesio_model::well_formed(target)
                            && ktesio_model::branch_task(&repo.root, target)?.is_none()))
                {
                    return Err(Error::usage("review needs a current task"));
                }
                let status = ktesio_verify::verification_status(&repo, target)?;
                if t.as_ref().is_some_and(|t| t.status == "stopped")
                    || status["next"] == "stop"
                    || matches!(status["state"].as_str(), Some("running" | "unknown"))
                {
                    return Err(Error::usage(
                        "resolve the prior stop or interrupted verification with the operator first",
                    ));
                }
                ktesio_verify::task_scope(t.as_ref())?
            }
            "goal" => {
                let (intents, invalid) = repo.load(&[Kind::Intent])?;
                if !invalid.is_empty()
                    || !intents.iter().any(|r| r.meta.id == *target)
                    || intents.iter().any(|r| r.meta.supersedes.contains(target))
                {
                    return Err(Error::usage("review needs the current goal part intent"));
                }
                None
            }
            "close" => None,
            _ => return Err(Error::usage("review verify, run, goal or close")),
        };
        let review = || {
            let mut buf = Vec::new();
            std::io::stdin().take(16385).read_to_end(&mut buf)?;
            if buf.len() > 16384 {
                return Err(Error::usage("review exceeds 16 KiB"));
            }
            if matches!(action.as_str(), "run" | "verify")
                && scope
                    != ktesio_verify::task_scope(
                        ktesio_guard::runnable_task(&store, target)?.as_ref(),
                    )?
            {
                return Err(Error::usage("task changed. Review the current plan"));
            }
            serde_json::from_slice(&buf).map_err(|e| Error::usage(format!("invalid review: {e}")))
        };
        let v = outcome::review(&repo, target, action, id, scope, review)?;
        crate::emit(json, &v, || {
            format!(
                "{v:#}
"
            )
        })?;
        return Ok(0);
    }
    let current = snapshot(&repo, &store, task, &q)?;
    let out = match args {
        [verb, _, kind, id, rest @ ..] if verb == "observe" => {
            use ktesio_model::outcome::{Event, Kind, observe};
            let parent = current["progress"]["parent"].as_str().ok_or_else(|| {
                Error::usage("select the original intent with ktb workflow focus INTENT")
            })?;
            let (kind, stage) = match (kind.as_str(), rest) {
                ("proof", [stage]) => (
                    Kind::Proof,
                    stage
                        .parse()
                        .map_err(|_| Error::usage("expected a positive proof stage"))?,
                ),
                ("attempt", []) => (Kind::Attempt, 0),
                ("prerequisite", []) => (Kind::Prerequisite, 0),
                ("merge", []) => (Kind::Merge, 0),
                _ => {
                    return Err(Error::usage(
                        "expected proof REF STAGE, attempt REF, merge REF or prerequisite REF",
                    ));
                }
            };
            let mut event = Event::new(task, kind, id);
            event.stage = stage;
            observe(&repo, parent, event)?;
            progress::report(&snapshot(&repo, &store, task, &q)?, now())
        }
        [verb, _] if matches!(verb.as_str(), "usage" | "prices") => {
            pricing::command(&repo, task, verb == "prices")?
        }
        [verb, _, host] if verb == "usage" && host == "codex" => pricing::codex(&repo, task)?,
        [verb, _] if verb == "inspect" => current,
        [verb, _] if verb == "progress" => progress::preview(&repo, &store, &cfg, &current)?,
        [verb, _, action, target] if verb == "readiness" => readiness(
            &approval(&control(&repo)?)?,
            &current,
            action,
            target,
            now(),
        ),
        [verb, _, action, target] if verb == "execute" => {
            if crate::work_items::destination(&repo)?.is_none() {
                return Err(Error::usage(
                    "ask where to track work first; ktb tracker choose",
                ));
            }
            execute(&repo, &store, &mut q, current, action, target)?
        }
        _ => return Err(Error::usage("see ktb workflow --help")),
    };
    crate::emit(json, &out, || format!("{out:#}\n"))?;
    Ok(0)
}
