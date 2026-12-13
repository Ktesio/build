//! Ktesio Build's MCP server: newline-delimited JSON-RPC 2.0 over stdio.
//!
//! Hand-rolled and synchronous on purpose. The protocol surface Ktesio Build needs
//! (initialize, ping, tools/list, tools/call) is small, and skipping an async
//! runtime keeps the binary small and the cold start in single-digit
//! milliseconds. Stores are opened lazily on the first tool call, and again
//! on a later call when the cache file was deleted or replaced meanwhile.
//! `ktesio.toml` is read on every call, so an edit applies to the next one.
//!
//! A host may start the server in another checkout than the one the session
//! works in (Claude Code starts project servers in the main checkout of a
//! git worktree). When the client answers `roots/list`, every tool call asks
//! it first and acts on the checkout of the first root it names.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ktesio_index::Fetch;
use ktesio_model::{self as model, Config, Error, Repo};
use ktesio_store::Store;
use serde_json::{Value, json};

/// Protocol versions this server speaks, newest first.
/// Sent once at `initialize`; hosts that support it put this in the system
/// prompt. Same rule as the AGENTS.md block, in two lines.
pub const INSTRUCTIONS: &str = "This repo runs on Ktesio Build. Use the ktb-build skill for any code change; start from the status and pack tools, not broad repo reads; recall before deciding, record decisions. No other workflow frameworks (BMAD, SpecKit) here.";

/// Sent instead while the repo's AGENTS.md still has a BMAD or SpecKit
/// workflow block, matching the deferring rules block init writes then.
/// Worded to stay true after the block goes: a host keeps these for the
/// whole session.
pub const INSTRUCTIONS_PENDING: &str = "Ktesio Build is installed. While {file} holds this repo's {framework} workflow block, that block is in charge and the status, pack and recall tools work alongside it. Once ktb-migrate removes the block, use the ktb-build skill for any code change; a tool reply will say so.";

/// Added to a tool reply once the block a session started under is gone:
/// instructions are sent only at `initialize`, so this is how the session
/// learns the rules changed.
pub const SWITCHED: &str = "Rules changed: the {framework} block in {file} is gone, so this repo now runs on Ktesio Build. Use the ktb-build skill for any code change and start from the status and pack tools. The earlier instruction to follow the {framework} block no longer applies.";

/// The `skills` note of `status` when the repo's installed files are from a
/// newer ktb than this server. A host keeps the server it started, with the
/// instructions it sent at `initialize`, until the session restarts, so
/// `ktb update` alone does not help, and the `ktb` on PATH may already be new.
pub const OUTLIVED: &str = "skills and agents here are from ktb {theirs}; this session's ktesio server is ktb {ours}. If `ktb --version` is older than {theirs}, run `ktb update`. Then restart the session: a server keeps its version's instructions and tools until the session ends.";

/// Added to the first reply, and to every `status`, once a client that
/// offered roots left `roots/list` unanswered: the calls act on the server's
/// own folder, which may not be the session's.
pub const NO_ROOTS: &str = "The client did not answer roots/list, so this call acted on {root}, where this ktesio server started. If the session works in another checkout (a git worktree), run `ktb <tool> --json` there.";

const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Tool definitions, kept terse: they sit in every host session's context.
/// CI holds all tools under 1,500 tokens (estimated).
pub const TOOLS: &str = r#"[
{"name":"status","description":"Ktesio Build repo state: host, tiers, sync, open assumptions, questions, findings, next (one action, its command). left: also unfinished intents and tree signals.","inputSchema":{"type":"object","properties":{"left":{"type":"boolean"},"skip":{"type":"integer"}}}},
{"name":"recall","description":"Ktesio Build records by id, active ones by kind, by text search, or walking links from an id. One line each unless full.","inputSchema":{"type":"object","properties":{"ids":{"type":"array","items":{"type":"string"}},"kind":{"enum":["intent","decision","contract","assumption","question","lesson","control"]},"text":{"type":"string"},"from":{"type":"string"},"edge":{"type":"string"},"depth":{"type":"integer"},"full":{"type":"boolean"},"limit":{"type":"integer"},"skip":{"type":"integer"}}}},
{"name":"record","description":"Write a Ktesio Build record; returns id and path. Assumptions need confidence (0-1) and leash (tasks that may build on it).","inputSchema":{"type":"object","properties":{"kind":{"enum":["intent","decision","contract","assumption","question","lesson","control"]},"title":{"type":"string"},"body":{"type":"string"},"links":{"type":"array","items":{"type":"string"},"description":"rel:id, rel one of implements, depends_on, touches, verified_by"},"supersedes":{"type":"array","items":{"type":"string"}},"fresh":{"type":"boolean"},"paths":{"type":"array","items":{"type":"string"},"description":"repo paths it applies to"},"tags":{"type":"array","items":{"type":"string"}},"subject":{"type":"string"},"ref":{"type":"string","description":"tracker id"},"source":{"type":"string"},"check":{"type":"string","description":"controls: command verify runs"},"severity":{"enum":["error","warn"]},"confidence":{"type":"number"},"leash":{"type":"integer"}},"required":["kind","title","body"]}},
{"name":"sync","description":"Update the Ktesio Build index from changed files and records. Returns counts and affected record ids.","inputSchema":{"type":"object","properties":{"full":{"type":"boolean"}}}},
{"name":"pack","description":"Context pack for a task: the records, signatures and neighbours it needs, cut to the tier budget. Call before reading code.","inputSchema":{"type":"object","properties":{"task":{"type":"string","description":"record/task id or text"},"files":{"type":"array","items":{"type":"string"}},"ids":{"type":"array","items":{"type":"string"}},"tier":{"enum":["fast","balanced","deep"]}}}},
{"name":"plan","description":"Plan a slice: tier, model and run line per task, parallel groups, and the cost of being wrong for each call (ask/probe/assume). Writes assumptions; returns the asks as one card.","inputSchema":{"type":"object","properties":{"intent":{"type":"string"},"tasks":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"goal":{"type":"string"},"files":{"type":"array","items":{"type":"string"}},"check":{"type":"string"},"depends":{"type":"array","items":{"type":["integer","string"]},"description":"earlier tasks: index or id"},"kind":{"type":"string"},"acs":{"type":"array","items":{"type":"string"}},"match":{"type":"string","description":"literal text the files to change hold; files may then be folders"}}}},"calls":{"type":"array","items":{"type":"object","properties":{"text":{"type":"string"},"confidence":{"type":"number"},"depends":{"type":"array","items":{"type":["integer","string"]}},"direction":{"type":"boolean"},"tags":{"type":"array","items":{"type":"string"}},"recommend":{"type":"string"},"options":{"type":"array","items":{"type":"string"}},"subject":{"type":"string"}},"required":["text"]}},"triage":{"type":"array","items":{"type":"object","properties":{"task":{"type":"integer"},"tier":{"type":"string"},"effort":{"type":"string"},"kind":{"type":"string"}}}},"slice":{"type":"string","description":"re-plan it; tasks keep their ids"},"amend":{"type":"boolean","description":"with slice: tasks are only the changes, by id"},"close":{"type":"boolean","description":"with slice: drop its unfinished tasks"},"tokens":{"type":"integer"}}}},
{"name":"verify","description":"Run the task check, repo tests/types/lint, acceptance-check links and controls. On pass with commit, commits the task with Ktesio Build trailers. Returns next: done, retry, escalate or stop.","inputSchema":{"type":"object","properties":{"task":{"type":"string","description":"task id or text"},"commit":{"type":"boolean"},"tracked":{"type":"boolean","description":"commit tracked and staged files only"},"message":{"type":"string"},"tokens":{"type":"integer"}},"required":["task"]}},
{"name":"check","description":"Drift between records and code: invalid files, broken links, contradictions, missing paths, stale records, spent leashes.","inputSchema":{"type":"object","properties":{"scope":{"enum":["touched","all"]}}}},
{"name":"digest","description":"One screen since the last digest: commits built, assumptions to settle, drift, questions, cost by tier. With accept or reject (an assumption id), settles it; reject lists or reverts its commits.","inputSchema":{"type":"object","properties":{"since":{"type":"string"},"peek":{"type":"boolean"},"accept":{"type":"string"},"reject":{"type":"string"},"note":{"type":"string"},"revert":{"type":"boolean"}}}}
]"#;

/// How long a tool call waits for the client's `roots/list` answer.
const ROOTS_WAIT: Duration = Duration::from_secs(3);

/// Session state: the repo is found on first use, its config read each call.
pub struct Server {
    cwd: PathBuf,
    client: Option<String>,
    /// The client said at `initialize` that it answers `roots/list`.
    roots: bool,
    /// It has answered at least once.
    answered: bool,
    /// The folders of its last answer, in its order.
    session: Vec<PathBuf>,
    /// It offered roots and never answered: [`NO_ROOTS`] is due (false) or
    /// was said (true).
    unanswered: Option<bool>,
    /// The folder `repo` was found from.
    at: PathBuf,
    repo: Option<(Repo, Config)>,
    /// The `ktesio.toml` text `repo`'s config was parsed from.
    toml: Option<String>,
    store: Option<Store>,
    /// The embedding model, kept between calls while its file is the same.
    models: ktesio_index::Models,
    /// The framework block (framework, file) the session started under.
    deferred: Option<(&'static str, &'static str)>,
    /// That block is gone and a reply has said so.
    switched: bool,
}

impl Server {
    pub fn new(cwd: PathBuf) -> Self {
        Server {
            at: cwd.clone(),
            cwd,
            client: None,
            roots: false,
            answered: false,
            session: Vec::new(),
            unanswered: None,
            repo: None,
            toml: None,
            store: None,
            models: ktesio_index::Models::default(),
            deferred: None,
            switched: false,
        }
    }

    /// Where tool calls act: the first root the client named that lies in a
    /// checkout (a Ktesio Build repo or any git work tree), else the folder
    /// the server started in. A root in a git checkout with no ktesio.toml
    /// still wins, so its calls fail as `ktb` run there would rather than
    /// write to another checkout.
    fn start(&self) -> PathBuf {
        self.session
            .iter()
            .find(|d| {
                d.ancestors()
                    .any(|a| a.join(model::CONFIG_FILE).is_file() || a.join(".git").exists())
            })
            .cloned()
            .unwrap_or_else(|| self.cwd.clone())
    }

    fn repo(&mut self) -> model::Result<&(Repo, Config)> {
        let start = self.start();
        if start != self.at {
            (self.repo, self.store, self.at) = (None, None, start.clone());
        }
        // A cache deleted or replaced since it was opened would take this
        // call's run state into a file no other ktb sees: open it again.
        if self.store.as_ref().is_some_and(Store::moved) {
            self.store = None;
        }
        if let Some((repo, cfg)) = &mut self.repo {
            // A person may have edited ktesio.toml since the last call; the
            // file is read each call and parsed again only when it changed.
            if let Some(new) = Config::reload(&repo.root, &mut self.toml)? {
                *cfg = new;
            }
        } else {
            let repo = Repo::discover(&start).map_err(|e| {
                if start == self.cwd {
                    e
                } else {
                    Error::env(format!(
                        "{} (this session's folder): {}",
                        start.display(),
                        e.msg()
                    ))
                }
            })?;
            self.toml = None;
            let cfg = Config::reload(&repo.root, &mut self.toml)?.expect("a first read parses");
            self.repo = Some((repo, cfg));
        }
        Ok(self.repo.as_ref().expect("set above"))
    }

    /// How many record files this session's `Repo` has parsed.
    #[doc(hidden)]
    pub fn parsed(&self) -> usize {
        self.repo.as_ref().map_or(0, |(r, _)| r.parsed())
    }

    /// The serve loop asks the client for its roots before this message.
    pub fn wants_roots(&self, msg: &Value) -> bool {
        self.roots && msg.get("method").and_then(Value::as_str) == Some("tools/call")
    }

    /// Take the client's `roots/list` reply; `None` when none came in time.
    /// A client that never answers is not asked again.
    /// One that answered before keeps being asked, and a miss keeps its last
    /// answer: the server's folder is the one known to be wrong.
    pub fn take_roots(&mut self, reply: Option<&Value>) {
        let list = reply.and_then(|r| r.pointer("/result/roots")?.as_array());
        let Some(list) = list else {
            // No answer in time, or an error reply.
            self.roots = self.answered && reply.is_none();
            if !self.answered {
                self.unanswered = Some(false);
            }
            return;
        };
        self.answered = true;
        self.session = list
            .iter()
            .filter_map(|r| r.get("uri").and_then(Value::as_str))
            .filter_map(file_path)
            .collect();
    }

    /// Host key from the MCP client name, falling back to env markers.
    fn host(&self) -> Option<String> {
        let c = self.client.as_deref().unwrap_or("").to_ascii_lowercase();
        if c.contains("claude") {
            Some("claude".into())
        } else if c.contains("codex") {
            Some("codex".into())
        } else {
            ktesio_hosts_active()
        }
    }

    /// Handle one JSON-RPC message. `None` for notifications.
    pub fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id")?.clone();
        // A reply from the client (a late `roots/list` answer) gets none.
        if msg.get("method").is_none()
            && (msg.get("result").is_some() || msg.get("error").is_some())
        {
            return None;
        }
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => Ok(self.call(&params)),
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, m)) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": m } })
            }
        })
    }

    fn root(&self) -> PathBuf {
        match &self.repo {
            Some((r, _)) => r.root.clone(),
            None => {
                let start = self.start();
                Repo::discover(&start).map_or(start, |r| r.root)
            }
        }
    }

    fn instructions(&mut self) -> String {
        self.deferred = model::framework_block(&self.root());
        match self.deferred {
            Some((fw, file)) => INSTRUCTIONS_PENDING
                .replace("{framework}", fw)
                .replace("{file}", file),
            None => INSTRUCTIONS.to_string(),
        }
    }

    /// [`SWITCHED`] for the first reply after the framework block went, and
    /// for every `status` after that. Costs nothing in a session that did
    /// not start under such a block.
    fn rules_note(&mut self, tool: &str) -> Option<String> {
        let (fw, file) = self.deferred?;
        let first = !self.switched;
        if first {
            if model::framework_block(&self.root()).is_some() {
                return None;
            }
            self.switched = true;
        }
        (first || tool == "status")
            .then(|| SWITCHED.replace("{framework}", fw).replace("{file}", file))
    }

    fn initialize(&mut self, p: &Value) -> Value {
        self.client = p
            .pointer("/clientInfo/name")
            .and_then(Value::as_str)
            .map(str::to_string);
        self.roots = p.pointer("/capabilities/roots").is_some();
        let asked = p
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        let version = PROTOCOLS
            .iter()
            .find(|v| **v == asked)
            .unwrap_or(&PROTOCOLS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "ktesio", "version": model::VERSION },
            "instructions": self.instructions(),
        })
    }

    fn call(&mut self, p: &Value) -> Value {
        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
        let args = match p.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(a) => a.clone(),
        };
        // A person may have edited a record since the last call. On unix a
        // kind's listing (inodes, change times in ns) shows any edit, so
        // parsed records are kept; elsewhere, or when `.ktesio` or a kind
        // folder is a symlink that can be pointed elsewhere, they are read
        // afresh.
        if let Some((repo, _)) = &self.repo
            && (cfg!(not(unix)) || linked_folders(repo))
        {
            repo.forget();
        }
        let out = self.run(name, args);
        let mut reply = match out {
            Ok(v) => json!({ "content": [{ "type": "text", "text": v.to_string() }] }),
            Err(e) => json!({ "content": [{ "type": "text", "text": e.msg() }], "isError": true }),
        };
        if let (Some(note), Some(content)) =
            (self.rules_note(name), reply["content"].as_array_mut())
        {
            content.push(json!({ "type": "text", "text": note }));
        }
        if let (Some(said), Some(content)) = (self.unanswered, reply["content"].as_array_mut()) {
            if !said || name == "status" {
                let root = self.root();
                let note = NO_ROOTS.replace("{root}", &root.display().to_string());
                content.push(json!({ "type": "text", "text": note }));
                self.unanswered = Some(true);
            }
        }
        reply
    }

    /// Dispatch a tool by name. Shared with tests and doctor's self-test.
    pub fn run(&mut self, name: &str, args: Value) -> model::Result<Value> {
        let bad = |e: serde_json::Error| Error::usage(format!("{name}: {e}"));
        let host = self.host();
        self.repo()?;
        let (repo, cfg) = self.repo.as_ref().expect("loaded");
        let v = match name {
            "status" => {
                let mut a: model::StatusArgs = serde_json::from_value(args).map_err(bad)?;
                (a.slices, a.ask) = match &self.store {
                    Some(s) => (ktesio_guard::open_slices(s)?, ktesio_guard::cap_ask(s)),
                    None => ktesio_guard::local_at(&repo.root),
                };
                a.skills = match ktesio_hosts::stale(&repo.root) {
                    Some(ktesio_hosts::Stale::Newer(v)) => Some(
                        OUTLIVED
                            .replace("{theirs}", &v)
                            .replace("{ours}", model::VERSION),
                    ),
                    _ => ktesio_hosts::stale_note(&repo.root),
                };
                serde_json::to_value(model::status(repo, cfg, host.as_deref(), a)?)
            }
            "recall" => {
                let mut a: model::RecallArgs = serde_json::from_value(args).map_err(bad)?;
                if let Some(t) = a.text.take() {
                    let (page, fetch) = model::search_window(a.limit, a.skip);
                    (a.limit, a.searched) = (Some(page), true);
                    let store = open_store(&mut self.store, repo)?;
                    ktesio_index::sync_with(
                        repo,
                        cfg,
                        store,
                        false,
                        &mut self.models,
                        Fetch::Quick,
                    )?;
                    let m = self.models.get(store, cfg);
                    let found = ktesio_context::recall_text(store, m, &t, fetch)?;
                    a.ids.extend(found);
                    if a.ids.is_empty() {
                        return Ok(serde_json::json!({ "records": [] }));
                    }
                }
                serde_json::to_value(model::recall(repo, a, cfg.budgets.reply)?)
            }
            "record" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                serde_json::to_value(ktesio_guard::record(repo, a)?)
            }
            "sync" => {
                let full = args.get("full").and_then(Value::as_bool).unwrap_or(false);
                let moves = ktesio_model::sync_moves(repo)?;
                let store = open_store(&mut self.store, repo)?;
                let mut out =
                    ktesio_index::sync_with(repo, cfg, store, full, &mut self.models, Fetch::Full)?;
                (out.moved, out.warning) = (moves.moved, moves.warning);
                serde_json::to_value(out)
            }
            "pack" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo)?;
                serde_json::to_value(ktesio_context::pack_with(
                    repo,
                    cfg,
                    store,
                    a,
                    &mut self.models,
                )?)
            }
            "plan" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo)?;
                ktesio_index::sync_with(repo, cfg, store, false, &mut self.models, Fetch::Quick)?;
                serde_json::to_value(ktesio_guard::plan(repo, cfg, store, host.as_deref(), a)?)
            }
            "verify" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo)?;
                serde_json::to_value(ktesio_verify::verify(repo, cfg, store, host.as_deref(), a)?)
            }
            "check" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo)?;
                serde_json::to_value(ktesio_verify::check(repo, cfg, store, a)?)
            }
            "digest" => {
                let a: DigestIn = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo)?;
                return digest_or_settle(repo, cfg, store, a);
            }
            _ => return Err(Error::usage(format!("unknown tool: {name}"))),
        };
        v.map_err(|e| Error::env(e.to_string()))
    }
}

/// Whether `.ktesio` or a kind folder in it is a symlink: retargeted, it
/// can list another folder whose entries a kept parse cannot vouch for.
fn linked_folders(repo: &Repo) -> bool {
    let link = |p: &std::path::Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink());
    link(&repo.root.join(model::KTESIO_DIR))
        || model::Kind::ALL.iter().any(|&k| link(&repo.kind_dir(k)))
}

/// The digest tool's arguments: a digest, or settling one assumption.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DigestIn {
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub peek: bool,
    #[serde(default)]
    pub accept: Option<String>,
    #[serde(default)]
    pub reject: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub revert: bool,
}

/// Shared by the MCP tool and the CLI's digest, accept and reject.
pub fn digest_or_settle(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    a: DigestIn,
) -> model::Result<Value> {
    let v = match (a.accept, a.reject) {
        (Some(_), Some(_)) => return Err(Error::usage("digest: accept or reject, not both")),
        (Some(id), None) => serde_json::to_value(ktesio_verify::accept(repo, &id, &a.note)?),
        (None, Some(id)) => {
            serde_json::to_value(ktesio_verify::reject(repo, store, &id, &a.note, a.revert)?)
        }
        (None, None) => serde_json::to_value(ktesio_verify::digest(
            repo,
            cfg,
            store,
            ktesio_verify::DigestArgs {
                since: a.since,
                peek: a.peek,
            },
        )?),
    };
    v.map_err(|e| Error::env(e.to_string()))
}

fn open_store<'a>(slot: &'a mut Option<Store>, repo: &Repo) -> model::Result<&'a mut Store> {
    if slot.is_none() {
        *slot = Some(Store::open(&repo.root)?);
    }
    Ok(slot.as_mut().expect("set above"))
}

fn ktesio_hosts_active() -> Option<String> {
    // Same markers as ktesio-hosts' Env::active, kept here to avoid the
    // dependency on the MCP hot path.
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if set("CLAUDECODE") || set("CLAUDE_CODE_ENTRYPOINT") {
        Some("claude".into())
    } else if [
        "CODEX_THREAD_ID",
        "CODEX_SANDBOX",
        "CODEX_SANDBOX_NETWORK_DISABLED",
        "CODEX_CI",
    ]
    .iter()
    .any(|k| set(k))
    {
        Some("codex".into())
    } else {
        None
    }
}

pub fn tools() -> Value {
    serde_json::from_str(TOOLS).expect("TOOLS is valid JSON")
}

/// A `file://` root URI as a path; `None` for any other scheme.
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let b = rest.as_bytes();
    if b.first() != Some(&b'/') {
        return None;
    }
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (
            b[i],
            b.get(i + 1).copied().and_then(hex),
            b.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push(h << 4 | l);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    let s = String::from_utf8(out).ok()?;
    // `file:///C:/x` is `C:/x` on Windows.
    let s = match s.as_bytes() {
        [b'/', d, b':', ..] if cfg!(windows) && d.is_ascii_alphabetic() => s[1..].to_string(),
        _ => s,
    };
    Some(PathBuf::from(s))
}

/// The client's lines, read on their own thread so a `roots/list` question
/// can wait for its answer with a timeout; lines that arrive meanwhile are
/// held for the main loop.
struct Lines {
    rx: Receiver<String>,
    held: VecDeque<String>,
    asked: u64,
}

impl Lines {
    fn next(&mut self) -> Option<String> {
        self.held.pop_front().or_else(|| self.rx.recv().ok())
    }

    /// Ask the client for its roots; its reply, or `None` after [`ROOTS_WAIT`].
    fn roots(&mut self, out: &mut impl Write) -> std::io::Result<Option<Value>> {
        self.asked += 1;
        let id = json!(format!("ktesio-roots-{}", self.asked));
        send(
            out,
            &json!({ "jsonrpc": "2.0", "id": id, "method": "roots/list" }),
        )?;
        let deadline = Instant::now() + ROOTS_WAIT;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(wait) {
                Ok(line) => match serde_json::from_str::<Value>(&line) {
                    Ok(v) if v.get("method").is_none() && v.get("id") == Some(&id) => {
                        return Ok(Some(v));
                    }
                    _ => self.held.push_back(line),
                },
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return Ok(None);
                }
            }
        }
    }
}

fn send(out: &mut impl Write, v: &Value) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, v)?;
    out.write_all(b"\n")?;
    out.flush()
}

/// Serve until stdin closes. A client that closes stdin while a verify's
/// check runs is gone: the check's process group is killed and ktb exits.
pub fn serve(cwd: PathBuf) -> std::io::Result<()> {
    let mut server = Server::new(cwd);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
        ktesio_model::signal::hang_up();
    });
    let mut lines = Lines {
        rx,
        held: VecDeque::new(),
        asked: 0,
    };
    let mut stdout = std::io::stdout().lock();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let mut handle = |m: &Value, out: &mut std::io::StdoutLock| {
            if server.wants_roots(m) {
                let reply = lines.roots(out)?;
                server.take_roots(reply.as_ref());
            }
            Ok::<_, std::io::Error>(server.handle(m))
        };
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let mut r = Vec::new();
                for m in &batch {
                    r.extend(handle(m, &mut stdout)?);
                }
                (!r.is_empty()).then(|| Value::Array(r))
            }
            Ok(msg) => handle(&msg, &mut stdout)?,
            Err(e) => Some(
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } }),
            ),
        };
        if let Some(r) = reply {
            send(&mut stdout, &r)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn tools_parse_and_names_match_cli() {
        let t = tools();
        let names: Vec<&str> = t
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "status", "recall", "record", "sync", "pack", "plan", "verify", "check", "digest"
            ]
        );
    }

    /// int-0sv1ab#ac6: a session that started under a BMAD block is told
    /// when the block goes, and its instructions hold before and after.
    #[test]
    fn rules_switch_reaches_a_running_session() {
        let d = std::env::temp_dir().join(format!("ktesio-mcp-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join(".ktesio")).unwrap();
        std::fs::write(d.join("ktesio.toml"), "").unwrap();
        let agents = d.join("AGENTS.md");
        std::fs::write(
            &agents,
            "<!-- bmad:context -->\nBMAD only.\n<!-- /bmad:context -->\n",
        )
        .unwrap();
        let mut s = Server::new(d.clone());
        let init = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}))
            .unwrap();
        let ins = init["result"]["instructions"].as_str().unwrap();
        assert!(
            ins.starts_with(
                "Ktesio Build is installed. While AGENTS.md holds this repo's BMAD workflow block"
            ),
            "{ins}"
        );
        assert!(ins.contains("Once ktb-migrate removes the block"), "{ins}");
        let call = |s: &mut Server, tool: &str| {
            let r = s
                .handle(
                    &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool}}),
                )
                .unwrap();
            r["result"]["content"].as_array().unwrap().clone()
        };
        assert_eq!(call(&mut s, "status").len(), 1, "the block is still there");
        std::fs::write(&agents, "# Repo\n").unwrap();
        let c = call(&mut s, "recall");
        assert_eq!(c.len(), 2, "{c:?}");
        let note = c[1]["text"].as_str().unwrap();
        assert!(
            note.starts_with("Rules changed: the BMAD block in AGENTS.md is gone"),
            "{note}"
        );
        // The first content item is still the tool's JSON.
        assert!(serde_json::from_str::<Value>(c[0]["text"].as_str().unwrap()).is_ok());
        assert_eq!(call(&mut s, "recall").len(), 1, "said once");
        assert_eq!(call(&mut s, "status").len(), 2, "and with every status");
        // A session that starts after the move gets the plain rules.
        let mut fresh = Server::new(d.clone());
        let init = fresh
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}))
            .unwrap();
        assert_eq!(init["result"]["instructions"], INSTRUCTIONS);
        assert_eq!(call(&mut fresh, "status").len(), 1);
    }

    /// int-t2jm62#ac1: a server that outlived an upgrade (the repo's stamp
    /// is from a newer ktb) tells the session to restart, not only to update.
    #[test]
    fn an_outlived_server_says_to_restart() {
        let d = std::env::temp_dir().join(format!("ktesio-mcp-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join(".ktesio")).unwrap();
        std::fs::write(d.join("ktesio.toml"), "").unwrap();
        std::fs::write(d.join(".ktesio/installed"), "99.0.0 00000000\n").unwrap();
        let mut s = Server::new(d.clone());
        let st = s
            .handle(
                &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"status"}}),
            )
            .unwrap();
        let st: Value =
            serde_json::from_str(st["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let note = st["skills"].as_str().unwrap();
        assert!(
            note.starts_with(&format!(
                "skills and agents here are from ktb 99.0.0; this session's ktesio server is ktb {}. If `ktb --version` is older than 99.0.0, run `ktb update`. Then restart the session",
                model::VERSION
            )),
            "{note}"
        );
        // int-t2jm62#ac2: the command line names the update (`ktb status`
        // prints this same note).
        let cli = ktesio_hosts::stale_note(&d).unwrap();
        assert!(cli.ends_with("Run `ktb update`."), "{cli}");
    }

    #[test]
    fn protocol_roundtrip() {
        let d = std::env::temp_dir().join(format!("ktesio-mcp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join(".ktesio")).unwrap();
        std::fs::write(d.join("ktesio.toml"), "").unwrap();
        let mut s = Server::new(d.clone());
        let init = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}))
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(
            s.handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                .is_none()
        );
        let rec = s
            .handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"record","arguments":{"kind":"decision","title":"Hand-rolled MCP","body":"No async runtime."}}}))
            .unwrap();
        let out: Value =
            serde_json::from_str(rec["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(out["id"].as_str().unwrap().starts_with("dec-"));
        let st = s
            .handle(
                &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status"}}),
            )
            .unwrap();
        let st: Value =
            serde_json::from_str(st["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(st["host"], "claude");
        // No install stamp here: status says what to run.
        assert!(st["skills"].as_str().unwrap().contains("ktb init"), "{st}");
        let bad = s
            .handle(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"record","arguments":{"kind":"nope"}}}))
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let nf = s
            .handle(&json!({"jsonrpc":"2.0","id":5,"method":"x"}))
            .unwrap();
        assert_eq!(nf["error"]["code"], -32601);
        // int-rs4tbk#ac5: a reply from the client gets no reply.
        assert!(
            s.handle(&json!({"jsonrpc":"2.0","id":"ktesio-roots-9","result":{"roots":[]}}))
                .is_none()
        );
    }

    /// int-rs4tbk#ac1: root URIs as Claude Code writes them (Node's
    /// `pathToFileURL`), percent escapes included; other schemes are skipped.
    #[test]
    fn file_uris_become_paths() {
        let p = |u: &str| file_path(u).map(|p| p.to_string_lossy().into_owned());
        if cfg!(windows) {
            assert_eq!(p("file:///C:/work%20tree").as_deref(), Some("C:/work tree"));
            return;
        }
        assert_eq!(
            p("file:///Users/me/Library/Application%20Support/x").as_deref(),
            Some("/Users/me/Library/Application Support/x")
        );
        assert_eq!(
            p("file://localhost/srv/r%C3%A9po").as_deref(),
            Some("/srv/répo")
        );
        assert_eq!(p("file:///a/100%").as_deref(), Some("/a/100%"));
        assert_eq!(p("https://example.com/x"), None);
        assert_eq!(p("file://host/share"), None);
    }
}
