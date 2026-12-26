//! `ktb tracker pull|push`: bidirectional sync between `.ktesio/intents/`
//! (`ref:` and `[[status]]`) and GitHub Issues via a pluggable transport
//! (int-76wdsa#ac3). Never overwrites human prose in either direction.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ktesio_model::{Config, Error, Kind, Record, RecordArgs, Repo, Result, Statuses, git};
use serde::{Deserialize, Serialize};

use crate::args::Args;

const DEFAULT_PREFIX: &str = "status:";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteIssue {
    pub number: u64,
    pub title: String,
    /// `"open"` or `"closed"`.
    pub state: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub html_url: String,
}

/// Patch sent on `push`: intentionally omits `body` so human prose on GitHub
/// Issues is never overwritten.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IssuePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
}

pub trait IssueTransport {
    fn list_issues(&self, repo: &str) -> Result<Vec<RemoteIssue>>;
    fn update_issue(&self, repo: &str, number: u64, patch: &IssuePatch) -> Result<RemoteIssue>;
    fn create_issue(
        &self,
        repo: &str,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<RemoteIssue>;
}

/// Offline JSON fixture transport (`--fixture PATH` or `KTESIO_TRACKER_FIXTURE`)
/// for deterministic tests with zero network access.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FixtureData {
    #[serde(default)]
    issues: Vec<RemoteIssue>,
    #[serde(default)]
    patches: Vec<RecordedPatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RecordedPatch {
    number: u64,
    patch: IssuePatch,
}

struct FixtureTransport {
    path: PathBuf,
}

impl FixtureTransport {
    fn load(&self) -> Result<FixtureData> {
        let text = std::fs::read_to_string(&self.path)
            .map_err(|e| Error::env(format!("{}: {e}", self.path.display())))?;
        serde_json::from_str(&text).map_err(|e| Error::env(format!("{}: {e}", self.path.display())))
    }

    fn save(&self, data: &FixtureData) -> Result<()> {
        let mut s = serde_json::to_string_pretty(data).expect("json");
        s.push('\n');
        ktesio_model::write_atomic(&self.path, s.as_bytes())
            .map_err(|e| Error::env(format!("{}: {e}", self.path.display())))
    }
}

impl IssueTransport for FixtureTransport {
    fn list_issues(&self, _repo: &str) -> Result<Vec<RemoteIssue>> {
        Ok(self.load()?.issues)
    }

    fn update_issue(&self, _repo: &str, number: u64, patch: &IssuePatch) -> Result<RemoteIssue> {
        let mut data = self.load()?;
        let issue = data
            .issues
            .iter_mut()
            .find(|i| i.number == number)
            .ok_or_else(|| Error::env(format!("issue #{number} not found in fixture")))?;
        if let Some(st) = &patch.state {
            issue.state = st.clone();
        }
        if let Some(labels) = &patch.labels {
            issue.labels = labels.clone();
        }
        let updated = issue.clone();
        data.patches.push(RecordedPatch {
            number,
            patch: patch.clone(),
        });
        self.save(&data)?;
        Ok(updated)
    }

    fn create_issue(
        &self,
        repo: &str,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<RemoteIssue> {
        let mut data = self.load()?;
        let next = data.issues.iter().map(|i| i.number).max().unwrap_or(0) + 1;
        let issue = RemoteIssue {
            number: next,
            title: title.to_string(),
            state: "open".into(),
            labels: labels.to_vec(),
            body: body.to_string(),
            html_url: format!("https://github.com/{repo}/issues/{next}"),
        };
        data.issues.push(issue.clone());
        self.save(&data)?;
        Ok(issue)
    }
}

/// Live GitHub Issues transport backed by `gh api` (zero added HTTP crate deps).
struct GhApiTransport;

impl GhApiTransport {
    fn run_gh(args: &[&str], stdin_json: Option<&str>) -> Result<String> {
        use std::io::Write;
        let mut cmd = Command::new("gh");
        cmd.args(args)
            .stdin(if stdin_json.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            Error::env(format!(
                "gh: {e} (install GitHub CLI `gh` and run `gh auth login`, or pass --fixture)"
            ))
        })?;
        if let Some(body) = stdin_json
            && let Some(mut sin) = child.stdin.take()
        {
            sin.write_all(body.as_bytes())?;
        }
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(Error::env(format!("gh api failed: {err}")));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn parse_issue(v: &serde_json::Value) -> Option<RemoteIssue> {
        // GitHub /issues returns pull requests too; skip PRs.
        if v.get("pull_request").is_some() {
            return None;
        }
        let number = v.get("number")?.as_u64()?;
        let title = v.get("title")?.as_str()?.to_string();
        let state = v.get("state")?.as_str()?.to_string();
        let labels = v
            .get("labels")
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|l| {
                        l.as_str()
                            .or_else(|| l.get("name").and_then(|n| n.as_str()))
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let body = v
            .get("body")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .to_string();
        let html_url = v
            .get("html_url")
            .and_then(|u| u.as_str())
            .unwrap_or("")
            .to_string();
        Some(RemoteIssue {
            number,
            title,
            state,
            labels,
            body,
            html_url,
        })
    }
}

impl IssueTransport for GhApiTransport {
    fn list_issues(&self, repo: &str) -> Result<Vec<RemoteIssue>> {
        let ep = format!("repos/{repo}/issues?state=all&per_page=100");
        let raw = Self::run_gh(&["api", "--paginate", &ep], None)?;
        let mut out = Vec::new();
        // `--paginate` may emit concatenated JSON arrays; deserialize via StreamDeserializer.
        for page in serde_json::Deserializer::from_str(&raw).into_iter::<serde_json::Value>() {
            let v = page.map_err(|e| Error::env(format!("gh api issues json: {e}")))?;
            if let Some(arr) = v.as_array() {
                for item in arr {
                    if let Some(issue) = Self::parse_issue(item) {
                        out.push(issue);
                    }
                }
            }
        }
        Ok(out)
    }

    fn update_issue(&self, repo: &str, number: u64, patch: &IssuePatch) -> Result<RemoteIssue> {
        let ep = format!("repos/{repo}/issues/{number}");
        let body = serde_json::to_string(patch).expect("json");
        let raw = Self::run_gh(&["api", "-X", "PATCH", &ep, "--input", "-"], Some(&body))?;
        let v: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| Error::env(format!("gh api patch json: {e}")))?;
        Self::parse_issue(&v).ok_or_else(|| Error::env("gh api patch returned no issue"))
    }

    fn create_issue(
        &self,
        repo: &str,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<RemoteIssue> {
        let ep = format!("repos/{repo}/issues");
        let payload = serde_json::json!({
            "title": title,
            "body": body,
            "labels": labels,
        })
        .to_string();
        let raw = Self::run_gh(&["api", "-X", "POST", &ep, "--input", "-"], Some(&payload))?;
        let v: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| Error::env(format!("gh api create json: {e}")))?;
        Self::parse_issue(&v).ok_or_else(|| Error::env("gh api create returned no issue"))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PullChange {
    pub intent: String,
    pub new_id: String,
    pub issue: u64,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PushChange {
    pub intent: String,
    pub issue: u64,
    pub state: String,
    pub labels: Vec<String>,
    pub created: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PullOut {
    pub action: &'static str,
    pub repo: String,
    pub dry_run: bool,
    pub updated: Vec<PullChange>,
    pub unchanged: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct PushOut {
    pub action: &'static str,
    pub repo: String,
    pub dry_run: bool,
    pub updated: Vec<PushChange>,
    pub unchanged: usize,
}

/// Parse an issue number from an intent's `ref` field:
/// `#123`, `GH-123`, `owner/repo#123`, `https://github.com/owner/repo/issues/123`.
pub fn parse_issue_ref(r: &str) -> Option<u64> {
    let t = r.trim();
    if let Some(n) = t.strip_prefix('#') {
        return n.parse().ok();
    }
    if let Some(n) = t.strip_prefix("GH-").or_else(|| t.strip_prefix("gh-")) {
        return n.parse().ok();
    }
    if let Some((_, n)) = t.rsplit_once('#')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return n.parse().ok();
    }
    if let Some((_, n)) = t.rsplit_once("/issues/") {
        let digits = n.split(['?', '#']).next().unwrap_or(n);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return digits.parse().ok();
        }
    }
    None
}

fn label_prefix(cfg: &Config) -> &str {
    if cfg.trackers.label_prefix.is_empty() {
        DEFAULT_PREFIX
    } else {
        cfg.trackers.label_prefix.as_str()
    }
}

fn label_for_status(cfg: &Config, status_name: &str) -> String {
    if let Some(custom) = cfg.trackers.status_labels.get(status_name) {
        return custom.clone();
    }
    format!("{}{status_name}", label_prefix(cfg))
}

fn managed_status_labels(cfg: &Config, statuses: &Statuses) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = cfg.trackers.status_labels.values().cloned().collect();
    for s in &statuses.list {
        set.insert(label_for_status(cfg, &s.name));
    }
    set
}

fn status_from_issue(cfg: &Config, statuses: &Statuses, issue: &RemoteIssue) -> String {
    let prefix = label_prefix(cfg);
    // 1. Explicit status_labels mapping wins.
    for (st_name, lbl) in &cfg.trackers.status_labels {
        if issue.labels.iter().any(|l| l.eq_ignore_ascii_case(lbl))
            && let Some(resolved) = statuses.resolve(st_name)
        {
            return resolved.name.clone();
        }
    }
    // 2. Prefix label `<prefix><status>` matching a known status.
    for lbl in &issue.labels {
        if let Some(rest) = lbl.strip_prefix(prefix)
            && let Some(resolved) = statuses.resolve(rest)
        {
            return resolved.name.clone();
        }
    }
    // 3. Fall back to GitHub issue open/closed state.
    if issue.state.eq_ignore_ascii_case("closed") {
        statuses
            .list
            .iter()
            .find(|s| s.done)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "done".into())
    } else {
        statuses
            .list
            .iter()
            .find(|s| !s.done && s.next)
            .or_else(|| statuses.list.iter().find(|s| !s.done))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "open".into())
    }
}

fn intent_status(r: &Record, statuses: &Statuses) -> String {
    for tag in &r.meta.tags {
        if let Some(rest) = tag.strip_prefix("status-")
            && let Some(s) = statuses.resolve(rest)
        {
            return s.name.clone();
        }
    }
    statuses
        .list
        .first()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "open".into())
}

fn active_intents(records: &[Record]) -> Vec<&Record> {
    let superseded: BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    records
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !superseded.contains(r.meta.id.as_str()))
        .collect()
}

fn detect_github_repo(root: &Path, cfg: &Config, explicit: Option<&str>) -> Result<String> {
    if let Some(r) = explicit.filter(|s| !s.trim().is_empty()) {
        return Ok(r.trim().to_string());
    }
    if !cfg.trackers.github.trim().is_empty() {
        return Ok(cfg.trackers.github.trim().to_string());
    }
    if let Ok(url) = git(root, &["remote", "get-url", "origin"]) {
        if let Some(slug) = parse_github_slug(url.trim()) {
            return Ok(slug);
        }
    }
    Err(Error::env(
        "no GitHub repository configured; set `[trackers] github = \"owner/repo\"` in ktesio.toml or pass --repo owner/repo",
    ))
}

fn parse_github_slug(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))?;
    let slug = rest.trim_end_matches(".git").trim_end_matches('/');
    let (owner, repo) = slug.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
        .then(|| format!("{owner}/{repo}"))
}

pub fn pull(
    repo: &Repo,
    cfg: &Config,
    gh_repo: &str,
    dry_run: bool,
    transport: &dyn IssueTransport,
) -> Result<PullOut> {
    let statuses = Statuses::of(cfg);
    let issues = transport.list_issues(gh_repo)?;
    let by_num: BTreeMap<u64, &RemoteIssue> = issues.iter().map(|i| (i.number, i)).collect();
    let (all, _) = repo.load(&Kind::ALL)?;
    let intents = active_intents(&all);

    let mut updated = Vec::new();
    let mut unchanged = 0usize;
    for r in intents {
        let Some(num) = parse_issue_ref(&r.meta.tracker) else {
            continue;
        };
        let Some(issue) = by_num.get(&num) else {
            continue;
        };
        let cur = intent_status(r, &statuses);
        let want = status_from_issue(cfg, &statuses, issue);
        if cur == want {
            unchanged += 1;
            continue;
        }
        let new_id = if dry_run {
            String::new()
        } else {
            let restated =
                crate::restate::restate_live(repo, &statuses, &want, &r.meta.id, None, None)?;
            restated.out.id
        };
        updated.push(PullChange {
            intent: r.meta.id.clone(),
            new_id,
            issue: num,
            from: cur,
            to: want,
        });
    }
    Ok(PullOut {
        action: "pull",
        repo: gh_repo.to_string(),
        dry_run,
        updated,
        unchanged,
    })
}

pub fn push(
    repo: &Repo,
    cfg: &Config,
    gh_repo: &str,
    dry_run: bool,
    create: bool,
    transport: &dyn IssueTransport,
) -> Result<PushOut> {
    let statuses = Statuses::of(cfg);
    let managed = managed_status_labels(cfg, &statuses);
    let issues = transport.list_issues(gh_repo)?;
    let by_num: BTreeMap<u64, &RemoteIssue> = issues.iter().map(|i| (i.number, i)).collect();
    let (all, _) = repo.load(&Kind::ALL)?;
    let intents = active_intents(&all);

    let mut updated = Vec::new();
    let mut unchanged = 0usize;
    for r in intents {
        let st_name = intent_status(r, &statuses);
        let is_done = statuses.resolve(&st_name).is_some_and(|s| s.done);
        let want_state = if is_done { "closed" } else { "open" }.to_string();
        let want_label = label_for_status(cfg, &st_name);

        if let Some(num) = parse_issue_ref(&r.meta.tracker) {
            let Some(issue) = by_num.get(&num) else {
                continue;
            };
            // Preserve every unrelated user label on GitHub; swap only managed status labels.
            let mut next_labels: Vec<String> = issue
                .labels
                .iter()
                .filter(|l| !managed.contains(l.as_str()))
                .cloned()
                .collect();
            next_labels.push(want_label.clone());

            let state_changed = !issue.state.eq_ignore_ascii_case(&want_state);
            let labels_changed = issue.labels != next_labels;
            if !state_changed && !labels_changed {
                unchanged += 1;
                continue;
            }
            if !dry_run {
                let patch = IssuePatch {
                    state: state_changed.then(|| want_state.clone()),
                    labels: labels_changed.then(|| next_labels.clone()),
                };
                transport.update_issue(gh_repo, num, &patch)?;
            }
            updated.push(PushChange {
                intent: r.meta.id.clone(),
                issue: num,
                state: want_state,
                labels: next_labels,
                created: false,
            });
        } else if create && !is_done {
            let labels = vec![want_label];
            let issue_num = if dry_run {
                0
            } else {
                let marker = format!("Synced from Ktesio Build intent `{}`.", r.meta.id);
                let found: Vec<_> = issues
                    .iter()
                    .filter(|i| i.body.lines().next() == Some(&marker))
                    .collect();
                let key = format!(
                    ".ktesio/cache/tracker-{:016x}.pending",
                    xxhash_rust::xxh3::xxh3_64(format!("{gh_repo}:{}", r.meta.id).as_bytes())
                );
                ktesio_model::stays_in_repo(&repo.root, &key)?;
                let created = match found.as_slice() {
                    [one] => (*one).clone(),
                    [] if !repo.root.join(&key).try_exists()? => {
                        ktesio_model::write_in_repo(&repo.root, &key, marker.as_bytes())?;
                        transport.create_issue(
                            gh_repo,
                            &r.meta.title,
                            &format!("{marker}\n\n{}", r.body.trim()),
                            &labels,
                        )?
                    }
                    _ => {
                        return Err(Error::usage(format!(
                            "ambiguous create for {}; reconcile the remote issue before retrying",
                            r.meta.id
                        )));
                    }
                };
                // Restate the intent only to attach `ref = "#<number>"`, keeping prose verbatim.
                let args = RecordArgs {
                    kind: Kind::Intent,
                    title: r.meta.title.clone(),
                    body: r.body.clone(),
                    links: r.meta.links.clone(),
                    supersedes: vec![r.meta.id.clone()],
                    paths: r.meta.paths.clone(),
                    tags: r.meta.tags.clone(),
                    subject: r.meta.subject.clone(),
                    tracker: Some(format!("#{}", created.number)),
                    source: r.meta.source.clone(),
                    confidence: r.meta.confidence,
                    leash: r.meta.leash,
                    check: r.meta.check.clone(),
                    severity: r.meta.severity.clone(),
                    fresh: false,
                    copied: true,
                };
                ktesio_model::record(repo, args)?;
                let _ = std::fs::remove_file(repo.root.join(key));
                created.number
            };
            updated.push(PushChange {
                intent: r.meta.id.clone(),
                issue: issue_num,
                state: want_state,
                labels,
                created: true,
            });
        }
    }
    Ok(PushOut {
        action: "push",
        repo: gh_repo.to_string(),
        dry_run,
        updated,
        unchanged,
    })
}

pub fn run(cwd: &Path, a: &mut Args, json: bool) -> Result<u8> {
    let dry_run = a.flag("dry-run");
    let create = a.flag("create");
    let fixture = a.value("fixture")?.or_else(|| {
        std::env::var("KTESIO_TRACKER_FIXTURE")
            .ok()
            .filter(|v| !v.is_empty())
    });
    let repo_arg = a.value("repo")?;
    let rest = a.rest()?;
    if !matches!(rest.first().map(String::as_str), Some("pull" | "push")) {
        if create || dry_run || repo_arg.is_some() {
            return Err(Error::usage("unexpected tracker options"));
        }
        return crate::work_items::command(&Repo::discover(cwd)?, &rest, json);
    }
    let [sub] = rest.as_slice() else {
        return Err(Error::usage(
            "usage: ktb tracker pull|push [--dry-run] [--create] [--repo owner/repo] [--fixture PATH]",
        ));
    };
    let repo = Repo::discover(cwd)?;
    let cfg = Config::load(&repo.root)?;
    let gh_repo = detect_github_repo(&repo.root, &cfg, repo_arg.as_deref())?;
    let _guard = if dry_run {
        None
    } else {
        Some(crate::workflow::lock(&repo)?)
    };
    if let Some(d) = crate::work_items::destination(&repo)?
        && (d.provider != "github" || d.target != gh_repo || !dry_run)
    {
        return Err(Error::usage(
            "use ktb tracker sync for the selected project destination",
        ));
    }
    let transport: Box<dyn IssueTransport> = match fixture {
        Some(p) => Box::new(FixtureTransport {
            path: PathBuf::from(p),
        }),
        None => Box::new(GhApiTransport),
    };
    match sub.as_str() {
        "pull" => {
            if create {
                return Err(Error::usage(
                    "--create is only valid with `ktb tracker push`",
                ));
            }
            let out = pull(&repo, &cfg, &gh_repo, dry_run, transport.as_ref())?;
            crate::emit(json, &out, || {
                let mut s = format!(
                    "tracker pull{}  {}  ({} updated, {} unchanged)\n",
                    if out.dry_run { " --dry-run" } else { "" },
                    out.repo,
                    out.updated.len(),
                    out.unchanged
                );
                for c in &out.updated {
                    s.push_str(&format!(
                        "  {} (#{}) {} -> {}{}\n",
                        c.intent,
                        c.issue,
                        c.from,
                        c.to,
                        if c.new_id.is_empty() {
                            String::new()
                        } else {
                            format!("  -> {}", c.new_id)
                        }
                    ));
                }
                s
            })?;
            Ok(0)
        }
        "push" => {
            let out = push(&repo, &cfg, &gh_repo, dry_run, create, transport.as_ref())?;
            crate::emit(json, &out, || {
                let mut s = format!(
                    "tracker push{}  {}  ({} updated, {} unchanged)\n",
                    if out.dry_run { " --dry-run" } else { "" },
                    out.repo,
                    out.updated.len(),
                    out.unchanged
                );
                for c in &out.updated {
                    let verb = if c.created { "created" } else { "updated" };
                    s.push_str(&format!(
                        "  {verb} #{} ({}) -> {} [{}]\n",
                        c.issue,
                        c.intent,
                        c.state,
                        c.labels.join(", ")
                    ));
                }
                s
            })?;
            Ok(0)
        }
        other => Err(Error::usage(format!(
            "unknown tracker subcommand {other:?}; use pull or push"
        ))),
    }
}
