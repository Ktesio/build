//! Ktesio Build's MCP server: newline-delimited JSON-RPC 2.0 over stdio.
//!
//! Hand-rolled and synchronous on purpose. The protocol surface Ktesio Build needs
//! (initialize, ping, tools/list, tools/call) is small, and skipping an async
//! runtime keeps the binary small and the cold start in single-digit
//! milliseconds. Stores are opened lazily on the first tool call, and again
//! on a later call when the cache file was deleted or replaced meanwhile.
//! `ktesio.toml` is read on every call, so an edit applies to the next one.
//!
//! `verify` and `sync` run on one worker thread with its own `Server`, so
//! the reader thread answers other requests while checks run or the model
//! downloads or the index is written; plan, record and digest queue behind them, and
//! `notifications/cancelled` for a verify's id kills its check (dec-azbncm).
//! No async runtime: std threads, one channel and one mutex.
//!
//! A host may start the server in another checkout than the one the session
//! works in (Claude Code starts project servers in the main checkout of a
//! git worktree). When the client answers `roots/list`, every tool call asks
//! it first and acts on the checkout of the first root it names.
//!
//! A server is never updated while it runs. Once a newer `ktb` is seen,
//! replies say so and calls that write are refused (see [`outlived`]).

mod outlived;

use std::collections::VecDeque;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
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

/// How long a read tool waits for the index while the worker holds a `sync`:
/// that one can write for longer than any wait worth blocking the session
/// for, so the tool answers from the index as it is.
const HURRY: Duration = Duration::from_millis(250);

/// How long a `sync` waits for the index: a read tool's own sync may be
/// writing the whole repo to it on the reader thread, and no request but
/// those sent after this one waits with it.
const SYNC_WAIT: Duration = Duration::from_secs(600);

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
    /// Looks for a newer ktb; [`serve`] has it watch the binaries too.
    watch: outlived::Watch,
    /// How long a call waits for the index's write lock.
    patience: Duration,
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
            watch: outlived::Watch::default(),
            patience: ktesio_store::BUSY,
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

    /// Let go of a repo or cache this call does not act on; returns the
    /// folder it does.
    fn settle(&mut self) -> PathBuf {
        let start = self.start();
        if start != self.at {
            (self.repo, self.store, self.at) = (None, None, start.clone());
        }
        // A cache deleted or replaced since it was opened would take this
        // call's run state into a file no other ktb sees: open it again.
        if self.store.as_ref().is_some_and(Store::moved) {
            self.store = None;
        }
        start
    }

    fn repo(&mut self) -> model::Result<&(Repo, Config)> {
        let start = self.settle();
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
        let (name, args) = tool_of(p);
        match self.outlived(name, &args) {
            Err(refusal) => refusal,
            Ok(old) => {
                let reply = self.answer(name, args);
                let mut notes = self.notes(name);
                notes.extend(old);
                with_notes(reply, notes)
            }
        }
    }

    /// Whether a newer ktb outlived this server: the note its replies then
    /// carry, or the whole reply to a call that would write.
    fn outlived(&mut self, name: &str, args: &Value) -> Result<Option<String>, Value> {
        self.settle();
        let root = self.root();
        let Some(old) = self.watch.check(&root, self.store.as_ref()) else {
            return Ok(None);
        };
        match old.refuse(name, args) {
            Some(text) => Err(with_notes(text_reply(&text, true), self.notes(name))),
            None => Ok(Some(old.note())),
        }
    }

    /// A tool's reply content, its error as an `isError` reply.
    fn answer(&mut self, name: &str, args: Value) -> Value {
        // A person may have edited a record since the last call. On unix a
        // kind's listing (inodes, change times in ns) shows any edit, so
        // parsed records are kept; elsewhere, or when `.ktesio` or a kind
        // folder is a symlink that can be pointed elsewhere, they are read
        // afresh. A record the worker thread wrote shows the same way.
        if let Some((repo, _)) = &self.repo
            && (cfg!(not(unix)) || linked_folders(repo))
        {
            repo.forget();
        }
        match self.run(name, args) {
            Ok(v) => text_reply(&v.to_string(), false),
            Err(e) => text_reply(e.msg(), true),
        }
    }

    /// The session notes due on this reply: [`SWITCHED`], [`NO_ROOTS`].
    fn notes(&mut self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        out.extend(self.rules_note(name));
        if let Some(said) = self.unanswered {
            if !said || name == "status" {
                let root = self.root();
                out.push(NO_ROOTS.replace("{root}", &root.display().to_string()));
                self.unanswered = Some(true);
            }
        }
        out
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
                (a.slices, a.ask, a.stopped, a.run_state) = match &self.store {
                    Some(s) if s.unwritable.is_none() => ktesio_guard::local_in(s),
                    _ => ktesio_guard::local_at(&repo.root),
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
                let mut said = ktesio_index::Said::default();
                if let Some(t) = a.text.take() {
                    let (page, fetch) = model::search_window(a.limit, a.skip);
                    (a.limit, a.searched) = (Some(page), true);
                    let store = store_to_read(&mut self.store, repo, self.patience)?;
                    said = ktesio_index::sync_to_read(repo, cfg, store, &mut self.models)?;
                    let m = self.models.get(store, cfg);
                    let found = ktesio_context::recall_text(store, m, &t, fetch)?;
                    a.ids.extend(found);
                    if a.ids.is_empty() {
                        let mut v = json!({ "records": [] });
                        for (k, why) in [("warning", said.warning), ("stale", said.stale)] {
                            if let Some(why) = why {
                                v[k] = why.into();
                            }
                        }
                        return Ok(v);
                    }
                }
                let mut out = model::recall(repo, a, cfg.budgets.reply)?;
                (out.warning, out.stale) = (said.warning, said.stale);
                serde_json::to_value(out)
            }
            "record" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                serde_json::to_value(ktesio_guard::record(repo, a)?)
            }
            "sync" => {
                let full = args.get("full").and_then(Value::as_bool).unwrap_or(false);
                let store = open_store(&mut self.store, repo, SYNC_WAIT)?;
                if !full {
                    ktesio_store::refuse_newer(&store.conn)?;
                }
                let moves = ktesio_model::sync_moves(repo)?;
                let mut out =
                    ktesio_index::sync_with(repo, cfg, store, full, &mut self.models, Fetch::Full)?;
                (out.moved, out.warning) = (moves.moved, out.warning.or(moves.warning));
                serde_json::to_value(out)
            }
            "pack" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = store_to_read(&mut self.store, repo, self.patience)?;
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
                let store = open_store(&mut self.store, repo, self.patience)?;
                ktesio_index::sync_with(repo, cfg, store, false, &mut self.models, Fetch::Quick)?;
                serde_json::to_value(ktesio_guard::plan(repo, cfg, store, host.as_deref(), a)?)
            }
            "verify" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = open_store(&mut self.store, repo, self.patience)?;
                serde_json::to_value(ktesio_verify::verify(repo, cfg, store, host.as_deref(), a)?)
            }
            "check" => {
                let a = serde_json::from_value(args).map_err(bad)?;
                let store = store_to_read(&mut self.store, repo, self.patience)?;
                serde_json::to_value(ktesio_verify::check(repo, cfg, store, a)?)
            }
            "digest" => {
                let a: DigestIn = serde_json::from_value(args).map_err(bad)?;
                let store = if a.accept.is_none() && a.reject.is_none() {
                    store_to_read(&mut self.store, repo, self.patience)?
                } else {
                    open_store(&mut self.store, repo, self.patience)?
                };
                return digest_or_settle(repo, cfg, store, a);
            }
            _ => return Err(Error::usage(format!("unknown tool: {name}"))),
        };
        v.map_err(|e| Error::env(e.to_string()))
    }
}

/// A `tools/call`'s tool name and arguments, `{}` when it sent none.
fn tool_of(p: &Value) -> (&str, Value) {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("");
    let args = match p.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(a) => a.clone(),
    };
    (name, args)
}

fn text_reply(text: &str, error: bool) -> Value {
    let mut r = json!({ "content": [{ "type": "text", "text": text }] });
    if error {
        r["isError"] = json!(true);
    }
    r
}

fn with_notes(mut reply: Value, notes: Vec<String>) -> Value {
    if let Some(content) = reply["content"].as_array_mut() {
        content.extend(
            notes
                .into_iter()
                .map(|n| json!({ "type": "text", "text": n })),
        );
    }
    reply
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

/// The cache, for a tool that may write run state: never a stand-in that a
/// read left in `slot`, which would lose it. Waits up to `patience` for
/// another connection's lock.
fn open_store<'a>(
    slot: &'a mut Option<Store>,
    repo: &Repo,
    patience: Duration,
) -> model::Result<&'a mut Store> {
    if slot.as_ref().is_none_or(|s| s.unwritable.is_some()) {
        *slot = Some(Store::open(&repo.root)?);
    }
    let store = slot.as_mut().expect("set above");
    store.patience(patience)?;
    Ok(store)
}

/// The cache for a tool that only reads. A stand-in is tried again each
/// time: the disk may have room again, and one opened read-only may not see
/// another ktb's writes. An index in memory is kept until then.
fn store_to_read<'a>(
    slot: &'a mut Option<Store>,
    repo: &Repo,
    patience: Duration,
) -> model::Result<&'a mut Store> {
    match slot {
        Some(s) if s.unwritable.is_none() => {}
        Some(s) if s.in_memory() => {
            if let Ok(s) = Store::open(&repo.root) {
                *slot = Some(s);
            }
        }
        _ => *slot = Some(Store::open_to_read(&repo.root)?),
    }
    let store = slot.as_mut().expect("set above");
    store.patience(patience)?;
    Ok(store)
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

/// The longest line the server takes from a client, its newline not counted.
const MAX_LINE: usize = 8 << 20;

/// A line of stdin as it came, or [`TooLong`].
type Line = Result<Vec<u8>, TooLong>;

/// A line over [`MAX_LINE`]: skipped, its id never read.
struct TooLong;

/// The next line of `r`, `None` at its end. The rest of a line over
/// [`MAX_LINE`] is read past, not kept.
fn read_line(r: &mut impl BufRead) -> std::io::Result<Option<Line>> {
    let mut line = Vec::new();
    r.by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.len() > MAX_LINE && line.last() != Some(&b'\n') {
        drop(line);
        r.skip_until(b'\n')?;
        return Ok(Some(Err(TooLong)));
    }
    Ok(Some(Ok(line)))
}

/// The client's lines, read on their own thread so a `roots/list` question
/// can wait for its answer with a timeout; lines that arrive meanwhile are
/// held for the main loop.
struct Lines {
    rx: Receiver<Line>,
    held: VecDeque<Line>,
    asked: u64,
}

impl Lines {
    fn next(&mut self) -> Option<Line> {
        self.held.pop_front().or_else(|| self.rx.recv().ok())
    }

    /// Ask the client for its roots; its reply, or `None` after [`ROOTS_WAIT`].
    fn roots(&mut self) -> std::io::Result<Option<Value>> {
        self.asked += 1;
        let id = json!(format!("ktesio-roots-{}", self.asked));
        send(&json!({ "jsonrpc": "2.0", "id": id, "method": "roots/list" }))?;
        let deadline = Instant::now() + ROOTS_WAIT;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(wait) {
                Ok(line) => match line.as_deref().map(serde_json::from_slice::<Value>) {
                    Ok(Ok(v)) if v.get("method").is_none() && v.get("id") == Some(&id) => {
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

/// Write one message as one line. It goes out as one buffer under the
/// stdout lock, so lines from the reader and worker threads never mix.
fn send(v: &Value) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(v)?;
    line.push(b'\n');
    let mut out = std::io::stdout().lock();
    out.write_all(&line)?;
    out.flush()
}

fn respond(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// What the reader thread knows of the worker's requests, behind one mutex.
#[derive(Default)]
struct Pending {
    /// Jobs handed to the worker and not yet answered.
    queued: usize,
    /// The `sync` calls among them.
    syncs: usize,
    /// The request id of the verify queued or in progress, unless the
    /// client cancelled it: a new verify is refused while one is set.
    verify: Option<Value>,
    /// The id of the verify the worker is running now.
    running: Option<Value>,
    /// Verifies the client cancelled that the worker has not finished.
    cancelled: Vec<Value>,
}

/// Work for the worker thread.
enum Job {
    Call(Box<Call>),
    /// A batch that holds a request for the worker: its calls run in
    /// order, and their replies go out in one array with the replies the
    /// reader thread already gave its other members.
    Batch(Vec<Call>, Vec<Value>),
}

struct Call {
    id: Value,
    name: String,
    args: Value,
    /// The client's roots and name, as the reader thread had them.
    session: Vec<PathBuf>,
    client: Option<String>,
    /// Session notes for its reply, settled when it arrived.
    notes: Vec<String>,
}

/// The one thread `verify` and `sync` run on, with its own [`Server`] and so
/// its own `Store` connection: a SQLite connection is not shared across threads.
/// Write tools sent while it holds a request queue behind it, in order.
struct Worker {
    jobs: Sender<Job>,
    pending: Arc<Mutex<Pending>>,
    thread: JoinHandle<()>,
}

/// Lock `m`, poisoned or not: a panic on the worker ends ktb anyway.
fn hold<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The write tools: they queue behind a verify or a sync in progress.
const QUEUED: &[&str] = &["plan", "record", "digest"];

impl Worker {
    fn start(cwd: PathBuf) -> Worker {
        let (jobs, rx) = std::sync::mpsc::channel();
        let pending = Arc::new(Mutex::new(Pending::default()));
        let shared = pending.clone();
        let thread = std::thread::spawn(move || {
            // A panic here would leave queued requests unanswered for good:
            // end ktb as a panic on the reader thread does.
            let work = std::panic::AssertUnwindSafe(|| work(cwd, rx, &shared));
            if std::panic::catch_unwind(work).is_err() {
                std::process::exit(101);
            }
        });
        Worker {
            jobs,
            pending,
            thread,
        }
    }

    /// Whether the worker holds a `sync`.
    fn syncing(&self) -> bool {
        hold(&self.pending).syncs > 0
    }

    /// Whether the worker holds a job, and the id of the verify pending
    /// on it that was not cancelled.
    fn state(&self) -> (bool, Option<Value>) {
        let p = hold(&self.pending);
        (p.queued > 0, p.verify.clone())
    }

    fn push(&self, job: Job) {
        {
            let mut p = hold(&self.pending);
            p.queued += 1;
            let calls = match &job {
                Job::Call(c) => std::slice::from_ref(&**c),
                Job::Batch(calls, _) => calls.as_slice(),
            };
            p.syncs += calls.iter().filter(|c| c.name == "sync").count();
            if let Some(v) = calls.iter().find(|c| c.name == "verify") {
                p.verify = Some(v.id.clone());
            }
        }
        // The worker only stops once this sender is dropped.
        let _ = self.jobs.send(job);
    }

    /// `notifications/cancelled` for the pending verify's id: kill its
    /// check through the stored process group, or skip it if not started.
    /// A new verify is taken at once and runs after it.
    fn cancel(&self, msg: &Value) {
        let Some(req) = msg.pointer("/params/requestId") else {
            return;
        };
        let mut p = hold(&self.pending);
        if p.verify.as_ref() != Some(req) {
            return;
        }
        p.verify = None;
        p.cancelled.push(req.clone());
        if p.running.as_ref() == Some(req) {
            ktesio_model::signal::cancel();
        }
    }

    /// No more requests: wait for the queued ones to finish.
    fn finish(self) {
        drop(self.jobs);
        let _ = self.thread.join();
    }
}

fn work(cwd: PathBuf, jobs: Receiver<Job>, pending: &Mutex<Pending>) {
    let mut server = Server::new(cwd);
    for job in jobs {
        let reply = match job {
            Job::Call(c) => {
                let id = c.id.clone();
                respond(id, run_call(&mut server, *c, pending))
            }
            Job::Batch(calls, mut replies) => {
                for c in calls {
                    let id = c.id.clone();
                    replies.push(respond(id, run_call(&mut server, c, pending)));
                }
                Value::Array(replies)
            }
        };
        // Only now, so a write the reader thread runs itself never runs
        // before one queued earlier.
        hold(pending).queued -= 1;
        // A client gone mid-request still gets the rest of the queue run,
        // as the reader thread would have.
        let _ = send(&reply);
    }
}

/// Run one request on the worker. A verify the client cancelled before
/// it started is answered without running; one cancelled while it runs
/// stops at its running or next check, and its error says it was
/// cancelled.
fn run_call(server: &mut Server, call: Call, pending: &Mutex<Pending>) -> Value {
    let Call {
        id,
        name,
        args,
        session,
        client,
        notes,
    } = call;
    (server.session, server.client) = (session, client);
    let verify = name == "verify";
    // Under the lock the reader cancels under, so a cancel lands on this
    // verify only.
    let skip = verify && {
        let mut p = hold(pending);
        match p.cancelled.iter().position(|c| *c == id) {
            Some(i) => {
                p.cancelled.remove(i);
                true
            }
            None => {
                p.running = Some(id.clone());
                ktesio_model::signal::uncancel();
                false
            }
        }
    };
    let mut reply = if skip {
        text_reply("verify cancelled: it had not started", true)
    } else {
        server.answer(&name, args)
    };
    if name == "sync" {
        hold(pending).syncs -= 1;
    }
    if verify && !skip {
        let mut p = hold(pending);
        p.running = None;
        ktesio_model::signal::uncancel();
        if let Some(i) = p.cancelled.iter().position(|c| *c == id) {
            p.cancelled.remove(i);
            if reply["isError"] == true {
                let text = reply.pointer("/content/0/text").and_then(Value::as_str);
                let text = format!("verify cancelled: {}", text.unwrap_or(""));
                reply = text_reply(&text, true);
            }
        }
        if p.verify.as_ref() == Some(&id) {
            p.verify = None;
        }
    }
    with_notes(reply, notes)
}

/// Where the reader thread sends a request.
enum Route {
    Here,
    Worker,
    /// A verify while another, this id, is pending.
    Busy(Value),
}

/// Route `msg`, given whether the worker holds a job and the id of the
/// verify pending on it.
fn route(msg: &Value, busy: bool, verify: Option<&Value>) -> Route {
    if msg.get("id").is_none() || msg.get("method").and_then(Value::as_str) != Some("tools/call") {
        return Route::Here;
    }
    match msg.pointer("/params/name").and_then(Value::as_str) {
        Some("verify") => match verify {
            Some(running) => Route::Busy(running.clone()),
            None => Route::Worker,
        },
        // It may download the model first, which can take minutes.
        Some("sync") => Route::Worker,
        Some(t) if QUEUED.contains(&t) && busy => Route::Worker,
        _ => Route::Here,
    }
}

fn busy_reply(msg: &Value, running: &Value) -> Value {
    let text = format!(
        "verify already running (request {running}): wait for its reply, or send notifications/cancelled with its id"
    );
    respond(msg["id"].clone(), text_reply(&text, true))
}

/// A request for the worker, with what the reader thread knows of the
/// session when it arrived; or its reply, when this server may not write.
fn hand_over(server: &mut Server, msg: &Value) -> Result<Call, Value> {
    let (name, args) = tool_of(&msg["params"]);
    let old = server
        .outlived(name, &args)
        .map_err(|refusal| respond(msg["id"].clone(), refusal))?;
    let name = name.to_string();
    let mut notes = server.notes(&name);
    notes.extend(old);
    Ok(Call {
        id: msg["id"].clone(),
        name,
        args,
        session: server.session.clone(),
        client: server.client.clone(),
        notes,
    })
}

/// What the reader thread makes of a request routed to it.
enum Here {
    Reply(Option<Value>),
    /// The index has nothing to answer from before the worker's sync ends:
    /// the call runs after it, on the worker.
    After(Call),
}

/// Answer `msg` on the reader thread. While the worker holds a `sync`, a
/// read tool waits only [`HURRY`] for the index and then answers from what
/// is in it.
fn answer_here(server: &mut Server, msg: &Value, syncing: bool) -> Here {
    let tool =
        msg.get("id").is_some() && msg.get("method").and_then(Value::as_str) == Some("tools/call");
    if !(syncing && tool) {
        return Here::Reply(server.handle(msg));
    }
    let call = match hand_over(server, msg) {
        Ok(c) => c,
        Err(refused) => return Here::Reply(Some(refused)),
    };
    server.patience = HURRY;
    let reply = server.answer(&call.name, call.args.clone());
    server.patience = ktesio_store::BUSY;
    let text = reply.pointer("/content/0/text").and_then(Value::as_str);
    if reply["isError"] == true && text.is_some_and(ktesio_index::unbuilt) {
        return Here::After(call);
    }
    Here::Reply(Some(respond(call.id, with_notes(reply, call.notes))))
}

fn is_cancel(m: &Value) -> bool {
    m.get("method").and_then(Value::as_str) == Some("notifications/cancelled")
}

/// Serve until stdin closes. `verify` and `sync` run on one worker thread, so
/// other requests are answered while they run (dec-azbncm). A client that closes
/// stdin while a verify's check runs is gone: the check's process group is
/// killed and ktb exits; otherwise queued requests finish first.
pub fn serve(cwd: PathBuf) -> std::io::Result<()> {
    let mut server = Server::new(cwd);
    server.watch = outlived::Watch::start();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Only the end of stdin ends the session (a failed read is one:
        // nothing more can come); a bad line gets an error reply.
        let mut stdin = std::io::stdin().lock();
        while let Ok(Some(line)) = read_line(&mut stdin) {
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
    let mut worker: Option<Worker> = None;
    let out = read_loop(&mut server, &mut lines, &mut worker);
    if let Some(w) = worker {
        w.finish();
    }
    out
}

fn read_loop(
    server: &mut Server,
    lines: &mut Lines,
    worker: &mut Option<Worker>,
) -> std::io::Result<()> {
    while let Some(line) = lines.next() {
        let parsed = match &line {
            Ok(l) if l.trim_ascii().is_empty() => continue,
            // Checks that strings are UTF-8; elsewhere JSON is ASCII.
            Ok(l) => serde_json::from_slice::<Value>(l).map_err(|e| (-32700, e.to_string())),
            Err(TooLong) => Err((
                -32600,
                format!(
                    "line too long: a message may be up to {} MiB",
                    MAX_LINE >> 20
                ),
            )),
        };
        let msg = match parsed {
            Ok(m) => m,
            Err((code, m)) => {
                send(
                    &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": code, "message": m } }),
                )?;
                continue;
            }
        };
        if let Value::Array(batch) = &msg {
            // A batch is answered as one array. Its members are routed as
            // single requests are, cancels first, so a verify sent with the
            // cancel of the running one is taken; when one goes to the
            // worker, so does the array, and the reader reads on.
            for m in batch.iter().filter(|m| is_cancel(m)) {
                if let Some(w) = worker.as_ref() {
                    w.cancel(m);
                }
            }
            let (mut busy, mut verify) = worker.as_ref().map(Worker::state).unwrap_or_default();
            let (mut here, mut calls) = (Vec::new(), Vec::new());
            for m in batch.iter().filter(|m| !is_cancel(m)) {
                let to = route(m, busy, verify.as_ref());
                if let Route::Busy(running) = &to {
                    here.push(busy_reply(m, running));
                    continue;
                }
                if server.wants_roots(m) {
                    let reply = lines.roots()?;
                    server.take_roots(reply.as_ref());
                }
                if let Route::Worker = to {
                    match hand_over(server, m) {
                        Ok(call) => {
                            if call.name == "verify" {
                                verify = Some(call.id.clone());
                            }
                            busy = true;
                            calls.push(call);
                        }
                        Err(refused) => here.push(refused),
                    }
                } else {
                    let syncing = worker.as_ref().is_some_and(Worker::syncing);
                    match answer_here(server, m, syncing) {
                        Here::Reply(r) => here.extend(r),
                        Here::After(call) => {
                            busy = true;
                            calls.push(call);
                        }
                    }
                }
            }
            if !calls.is_empty() {
                let w = worker.get_or_insert_with(|| Worker::start(server.cwd.clone()));
                w.push(Job::Batch(calls, here));
            } else if !here.is_empty() {
                send(&Value::Array(here))?;
            }
            continue;
        }
        if is_cancel(&msg) {
            if let Some(w) = worker.as_ref() {
                w.cancel(&msg);
            }
            continue;
        }
        let (busy, verify) = worker.as_ref().map(Worker::state).unwrap_or_default();
        let to = route(&msg, busy, verify.as_ref());
        if let Route::Busy(running) = to {
            send(&busy_reply(&msg, &running))?;
            continue;
        }
        if server.wants_roots(&msg) {
            let reply = lines.roots()?;
            server.take_roots(reply.as_ref());
        }
        match to {
            Route::Worker => match hand_over(server, &msg) {
                Ok(call) => {
                    let w = worker.get_or_insert_with(|| Worker::start(server.cwd.clone()));
                    w.push(Job::Call(Box::new(call)));
                }
                Err(refused) => send(&refused)?,
            },
            _ => {
                let syncing = worker.as_ref().is_some_and(Worker::syncing);
                match answer_here(server, &msg, syncing) {
                    Here::Reply(Some(r)) => send(&r)?,
                    Here::Reply(None) => {}
                    Here::After(call) => {
                        let w = worker.get_or_insert_with(|| Worker::start(server.cwd.clone()));
                        w.push(Job::Call(Box::new(call)));
                    }
                }
            }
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
