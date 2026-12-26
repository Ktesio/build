//! Shared work item protocol. The controlled host owns CLI/MCP credentials and reads
//! the remote state before and after mutations. Never infer a provider from origin.
use crate::workflow::{invoke, now};
use ktesio_model::{Error, Repo, Result, stays_in_repo, write_in_repo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use ktesio_model::{TRACKER_CHOICE as CONFIG, TRACKER_QUEUE as STATE};
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    pub provider: String,
    pub target: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Change {
    key: String,
    event: String,
    evidence: String,
    operation: String,
    attempted: bool,
    #[serde(default)]
    revision: String,
    #[serde(default)]
    plan: String,
}
#[derive(Serialize, Deserialize)]
struct Link {
    id: String,
    version: String,
    event: String,
    evidence: String,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Queue {
    destination: Option<Destination>,
    links: BTreeMap<String, Link>,
    pub pending: Vec<Change>,
    last_confirmed: Option<u64>,
}

fn read<T: serde::de::DeserializeOwned>(repo: &Repo, path: &str) -> Result<Option<T>> {
    stays_in_repo(&repo.root, path)?;
    match std::fs::read(repo.root.join(path)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| Error::env(format!("{path}: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn destination(repo: &Repo) -> Result<Option<Destination>> {
    let dest: Option<Destination> = read(repo, CONFIG)?;
    if let Some(d) = &dest {
        d.validate()?;
    }
    Ok(dest)
}

impl Destination {
    fn validate(&self) -> Result<()> {
        if !matches!(
            self.provider.as_str(),
            "github" | "linear" | "fibery" | "azdo" | "none"
        ) || (self.provider == "none") != self.target.trim().is_empty()
            || self.target.chars().any(char::is_control)
        {
            return Err(Error::usage(
                "choose github, linear, fibery or azdo and an explicit destination, or none alone",
            ));
        }
        Ok(())
    }
}

// An amended plan or an uncommitted pivot can leave HEAD unchanged.
fn plan_version(repo: &Repo, key: &str) -> Result<String> {
    if !key.starts_with("int-") {
        return Ok(String::new());
    }
    let (records, invalid) = repo.load(&[ktesio_model::Kind::Intent])?;
    if !invalid.is_empty()
        || !records.iter().any(|r| r.meta.id == key)
        || records
            .iter()
            .any(|r| r.meta.supersedes.iter().any(|id| id == key))
    {
        return Err(Error::usage(
            "missing or superseded intent; reconcile the plan before replay",
        ));
    }
    let body = &records.iter().find(|r| r.meta.id == key).unwrap().body;
    let mut stamp = body.clone();
    if let Some(db) = ktesio_store::open_read_only(&repo.root) {
        let snapshot = || -> ktesio_store::rusqlite::Result<String> {
            let conn = db?;
            conn.query_row("SELECT COALESCE(json_group_array(json_array(id,goal,files,chk,depends,acs)),'[]')
             FROM (SELECT t.id,t.goal,t.files,t.chk,t.depends,t.acs FROM tasks t JOIN slices s ON t.slice=s.id WHERE s.intent=?1 ORDER BY t.id)", [key],|r|r.get(0))
        };
        stamp.push_str(&snapshot().map_err(|e| Error::env(e.to_string()))?);
    }
    Ok(format!(
        "{:016x}",
        xxhash_rust::xxh3::xxh3_64(stamp.as_bytes())
    ))
}

impl Queue {
    pub fn load(repo: &Repo) -> Result<Self> {
        let mut q: Self = read(repo, STATE)?.unwrap_or_default();
        let d = destination(repo)?;
        if q.destination != d {
            if !q.pending.is_empty() {
                return Err(Error::usage(
                    "work item destination changed with updates pending; restore the original target and reconcile first",
                ));
            }
            q = Self {
                destination: d,
                ..Default::default()
            };
        }
        Ok(q)
    }
    fn save(&self, repo: &Repo) -> Result<()> {
        write_in_repo(
            &repo.root,
            STATE,
            &serde_json::to_vec(self).expect("queue JSON"),
        )?;
        Ok(())
    }
    pub fn summary(&self) -> Value {
        json!({"destination":self.destination,"pending":self.pending.len(),"last_confirmed":self.last_confirmed,"next":if self.destination.is_none(){"ask where to track work, including none"}else if self.pending.is_empty(){"current local queue"}else{"ktb tracker sync"}})
    }
    pub fn link_for(&self, key: &str) -> Value {
        json!(self.links.get(key))
    }
    pub fn linked(&self, key: &str) -> bool {
        self.links.contains_key(key)
            || self
                .destination
                .as_ref()
                .is_some_and(|d| d.provider == "none")
    }
    pub fn confirmed(&self, key: &str, events: &[&str]) -> bool {
        self.destination
            .as_ref()
            .is_some_and(|d| d.provider == "none")
            || self
                .links
                .get(key)
                .is_some_and(|l| events.contains(&l.event.as_str()))
    }
    pub fn enqueue(&mut self, repo: &Repo, key: &str, event: &str, evidence: &str) -> Result<()> {
        let d = self
            .destination
            .as_ref()
            .ok_or_else(|| Error::usage("ask where to keep work items, then ktb tracker choose"))?;
        if d.provider == "none" {
            return Ok(());
        }
        if key.trim().is_empty()
            || evidence.trim().is_empty()
            || evidence.len() > 1024
            || key.len() > 128
            || !matches!(
                event,
                "planned"
                    | "started"
                    | "blocked"
                    | "changed"
                    | "verified"
                    | "merged"
                    | "published"
                    | "confirmed"
                    | "closed"
                    | "reopened"
            )
        {
            return Err(Error::usage(
                "expected a work key, lifecycle event and short shareable evidence",
            ));
        }
        if self
            .pending
            .iter()
            .rev()
            .find(|c| c.key == key)
            .map(|c| c.event == event && c.evidence == evidence)
            .unwrap_or_else(|| {
                self.links
                    .get(key)
                    .is_some_and(|l| l.event == event && l.evidence == evidence)
            })
        {
            return Ok(());
        }
        self.pending.push(Change {
            key: key.into(),
            event: event.into(),
            evidence: evidence.into(),
            operation: format!(
                "{}-{}",
                ktesio_model::new_id("op"),
                ktesio_model::new_id("write")
            ),
            attempted: false,
            revision: ktesio_model::resolve_head(&repo.root)?.unwrap_or_default(),
            plan: plan_version(repo, key)?,
        });
        self.save(repo)
    }

    pub fn check_link(&self, repo: &Repo, key: &str) -> Result<()> {
        let Some(link) = self.links.get(key) else {
            return Ok(());
        };
        let req = json!({"destination":self.destination,"change":{"key":key},"link":link});
        let v = invoke(repo, "tracker-read", &req, 30)?;
        if v["destination"] != req["destination"]
            || v["key"] != key
            || v["matches"] != 1
            || v["id"] != link.id
            || v["version"] != link.version
            || (!link.event.is_empty()
                && (v["event"] != link.event || v["evidence"] != link.evidence))
        {
            return Err(Error::usage(
                "the linked item changed; review its current plan, reconcile human edits and bind the reviewed revision",
            ));
        }
        Ok(())
    }

    pub fn sync(&mut self, repo: &Repo) -> Result<()> {
        let Some(d) = self.destination.clone() else {
            return Err(Error::usage("choose a work item destination first"));
        };
        if d.provider == "none" {
            return Ok(());
        }
        if self.pending.is_empty() {
            for key in self.links.keys() {
                self.check_link(repo, key)?;
            }
            if !self.links.is_empty() {
                self.last_confirmed = Some(now());
                self.save(repo)?;
            }
        }
        while let Some(c) = self.pending.first().cloned() {
            let link = self.links.get(&c.key);
            let request = json!({"destination":d,"change":c,"link":link});
            let read_remote = || -> Result<Value> {
                let v = invoke(repo, "tracker-read", &request, 30)?;
                if v["destination"] != request["destination"]
                    || v["key"] != c.key
                    || v["matches"].as_u64().is_none_or(|n| n > 1)
                {
                    return Err(Error::usage(
                        "wrong destination or ambiguous work item; reconcile with the tracker owner",
                    ));
                }
                Ok(v)
            };
            let mut observed = read_remote()?;
            if observed["operation"] != c.operation {
                if c.attempted && observed["confirmed_absent"] != c.operation {
                    return Err(Error::usage(
                        "write outcome unknown; confirm the operation marker remotely before retrying",
                    ));
                }
                if c.attempted {
                    // The adapter explicitly proved absence for this operation.
                    // Preserve that proof even if a pivot now forbids replay.
                    self.pending[0].attempted = false;
                    self.save(repo)?;
                }
                if c.plan != plan_version(repo, &c.key)?
                    || c.revision != ktesio_model::resolve_head(&repo.root)?.unwrap_or_default()
                {
                    return Err(Error::usage(
                        "revision changed while offline; review queued work before replay",
                    ));
                }
                match link {
                    Some(l)
                        if observed["matches"] == 1
                            && observed["id"] == l.id
                            && observed["version"] == l.version => {}
                    None if observed["matches"] == 0 => {}
                    None if observed["matches"] == 1
                        && observed["id"].as_str().is_some_and(|s| !s.is_empty())
                        && observed["version"].as_str().is_some_and(|s| !s.is_empty()) =>
                    {
                        // A pre-existing item must be explicitly bound before writing.
                        return Err(Error::usage(
                            "existing item found; use ktb tracker bind KEY ID VERSION after review",
                        ));
                    }
                    _ => {
                        return Err(Error::usage(
                            "work item changed; review human edits and bind the current ID and version",
                        ));
                    }
                }
                self.pending[0].attempted = true;
                self.save(repo)?;
                invoke(repo, "tracker-write", &request, 30)?;
                observed = read_remote()?;
            }
            if observed["matches"] != 1
                || observed["operation"] != c.operation
                || observed["event"] != c.event
                || observed["evidence"] != c.evidence
                || link.is_some_and(|l| observed["id"] != l.id)
                || ["id", "version"]
                    .iter()
                    .any(|k| observed[*k].as_str().is_none_or(|s| s.is_empty()))
            {
                return Err(Error::usage(
                    "tracker did not confirm the requested fields; keep pending and reconcile",
                ));
            }
            self.links.insert(
                c.key,
                Link {
                    id: observed["id"].as_str().unwrap().into(),
                    version: observed["version"].as_str().unwrap().into(),
                    event: c.event,
                    evidence: c.evidence,
                },
            );
            self.pending.remove(0);
            self.last_confirmed = Some(now());
            self.save(repo)?;
        }
        Ok(())
    }
}

pub fn command(repo: &Repo, args: &[String], json: bool) -> Result<u8> {
    let _lock = crate::workflow::lock(repo)?;
    let mut q = Queue::load(repo)?;
    let mut out = None;
    match args {
        [action, provider, target @ ..] if action == "choose" && target.len() <= 1 => {
            let d = Destination {
                provider: provider.clone(),
                target: target.first().cloned().unwrap_or_default(),
            };
            d.validate()?;
            if q.destination.as_ref() != Some(&d) {
                if !q.pending.is_empty() {
                    return Err(Error::usage(
                        "reconcile pending work before switching trackers",
                    ));
                }
                write_in_repo(
                    &repo.root,
                    CONFIG,
                    &serde_json::to_vec_pretty(&d).expect("destination"),
                )?;
                q = Queue {
                    destination: Some(d),
                    ..Default::default()
                };
                q.save(repo)?;
            }
        }
        [action] if action == "guide" => {
            let guide = match q.destination.as_ref().map(|d| d.provider.as_str()) {
                Some("github") => {
                    "Use gh auth status and gh issue list --state all --repo OWNER/REPO. Match the intent marker, then gh issue view NUMBER --json number,state,labels,updatedAt,body. Bind the number and updatedAt. Use gh issue create only on confirmed absence. Edit managed labels and progress only, preserving human notes. Read back the number, state and fields."
                }
                Some("linear") => {
                    "Use Linear MCP. Resolve workspace, team, project and workflow states. Find issues by ID or exact intent marker including archived work. Bind the ID and updatedAt. Create only if absent, or update the mapped issue fields. Read back team, project, state and evidence."
                }
                Some("fibery") => {
                    "Use Fibery MCP schema to resolve workspace, database, workflow, fields and relationships. Query by entity ID or exact intent marker. Bind its ID and revision. Create only if absent or update mapped fields. Read the entity again and verify relationships, state and evidence."
                }
                Some("azdo") => {
                    "Use the Azure DevOps extension for az boards. Specify organization and project. Check work item types and states. Use az boards query and az boards work-item show --id ID. Bind ID and rev. Use work-item create only if absent or update the selected fields. Read back ID, revision, state and evidence."
                }
                Some("none") => "No external work items. Do not prompt or call a provider.",
                _ => {
                    "Ask where to keep work items. Recommend the confirmed project or offer another destination or none."
                }
            };
            out = Some(json!({"destination":q.destination,"guide":guide}));
        }
        [action] if action == "status" => out = Some(json!({"summary":q.summary(),"items":q})),
        [action, key, event, evidence] if action == "queue" => {
            q.enqueue(repo, key, event, evidence)?
        }
        [action] if action == "sync" => q.sync(repo)?,
        [action, op] if action == "retire" => {
            let change = q
                .pending
                .first()
                .filter(|c| &c.operation == op && !c.attempted)
                .ok_or_else(|| Error::usage("only the first unsent change can be retired"))?;
            let dir = crate::workflow::control(repo)?;
            let approval: Value = serde_json::from_slice(&std::fs::read(dir.join("retire.json"))?)
                .map_err(|_| Error::usage("invalid retirement approval"))?;
            if !op.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || approval["root"] != json!(repo.root.canonicalize()?)
                || approval["destination"] != json!(q.destination)
                || approval["change"] != json!(change)
                || approval["reason"]
                    .as_str()
                    .is_none_or(|v| v.trim().is_empty())
                || approval["expires"].as_u64().unwrap_or_default() <= now()
            {
                return Err(Error::usage(
                    "operator approval must name this checkout, destination, change, reason and expiry",
                ));
            }
            // Archive first. After a crash the same approval can finish removing
            // this exact operation, but cannot apply to the following one.
            let archive = dir.join(format!("retired-{op}.json"));
            ktesio_model::write_atomic(&archive, approval.to_string().as_bytes())?;
            q.pending.remove(0);
            q.save(repo)?;
        }
        [action, op] if action == "review" => {
            let change = q
                .pending
                .first_mut()
                .filter(|c| &c.operation == op && !c.attempted)
                .ok_or_else(|| Error::usage("review the first unsent operation by ID"))?;
            change.plan = plan_version(repo, &change.key)?;
            change.revision = ktesio_model::resolve_head(&repo.root)?.unwrap_or_default();
            q.save(repo)?;
        }
        [action, key, id, version]
            if action == "bind"
                && !id.is_empty()
                && !version.is_empty()
                && q.destination.as_ref().is_some_and(|d| d.provider != "none") =>
        {
            if q.pending.iter().any(|c| &c.key == key && c.attempted) {
                return Err(Error::usage("cannot rebind an uncertain write"));
            }
            let previous = q
                .links
                .get(key)
                .filter(|l| &l.id == id && &l.version == version);
            q.links.insert(
                key.clone(),
                Link {
                    id: id.clone(),
                    version: version.clone(),
                    event: previous.map(|l| l.event.clone()).unwrap_or_default(),
                    evidence: previous.map(|l| l.evidence.clone()).unwrap_or_default(),
                },
            );
            q.save(repo)?;
        }
        _ => return Err(Error::usage("see ktb tracker --help")),
    }
    let v = out.unwrap_or_else(|| q.summary());
    crate::emit(json, &v, || format!("{v:#}\n"))?;
    Ok(0)
}
