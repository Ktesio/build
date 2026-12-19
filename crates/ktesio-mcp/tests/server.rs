//! The MCP request handler driven with JSON-RPC values: the protocol
//! methods, every tool through `tools/call`, and the error replies.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ktesio_mcp::{DigestIn, Server, digest_or_settle, tools};
use ktesio_model::{Config, Repo};
use ktesio_store::Store;
use serde_json::{Value, json};

/// A git repo with `ktesio.toml` (index model off) and one source file.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let d = std::env::temp_dir().join(format!("ktesio-mcp-srv-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(".ktesio")).unwrap();
        fs::create_dir_all(d.join("src")).unwrap();
        fs::write(d.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        fs::write(
            d.join("src/ledger.rs"),
            "//! Ledger.\n\n/// Post a transfer.\npub fn post_transfer(cents: i64) -> i64 { cents }\n",
        )
        .unwrap();
        let s = Sandbox(d);
        s.git(&["init", "-q"]);
        s.git(&["add", "-A"]);
        s.git(&["commit", "-q", "-m", "init"]);
        s
    }
    fn root(&self) -> &Path {
        &self.0
    }
    fn git(&self, args: &[&str]) {
        let st = Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?}");
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Removes a folder a test made by hand when the test ends, failing or not.
struct Rm(PathBuf);

impl Drop for Rm {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn req(s: &mut Server, id: i64, method: &str, params: Value) -> Value {
    s.handle(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
        .expect("a request gets a reply")
}

/// `tools/call`: (isError, the first text, every text).
fn call(s: &mut Server, name: &str, args: Value) -> (bool, String, Vec<String>) {
    let r = req(s, 9, "tools/call", json!({"name": name, "arguments": args}));
    assert_eq!(r["jsonrpc"], "2.0");
    assert_eq!(r["id"], 9);
    let res = &r["result"];
    let texts: Vec<String> = res["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            assert_eq!(c["type"], "text");
            c["text"].as_str().unwrap().to_string()
        })
        .collect();
    (res["isError"] == true, texts[0].clone(), texts)
}

fn ok(s: &mut Server, name: &str, args: Value) -> Value {
    let (err, text, _) = call(s, name, args);
    assert!(!err, "{name}: {text}");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}: {text}"))
}

fn err(s: &mut Server, name: &str, args: Value) -> String {
    let (err, text, _) = call(s, name, args);
    assert!(err, "{name} should fail: {text}");
    text
}

#[test]
fn protocol_methods() {
    let sb = Sandbox::new("proto");
    let mut s = Server::new(sb.root().to_path_buf());
    let init = req(
        &mut s,
        1,
        "initialize",
        json!({"protocolVersion": "1999-01-01", "clientInfo": {"name": "Codex CLI"}}),
    );
    let r = &init["result"];
    assert_eq!(
        r["protocolVersion"], "2025-11-25",
        "unknown asks get the newest"
    );
    assert_eq!(r["serverInfo"]["name"], "ktesio");
    assert_eq!(r["serverInfo"]["version"], ktesio_model::VERSION);
    assert!(r["capabilities"]["tools"].is_object());
    assert!(r["instructions"].is_string());
    // The client name picks the host status reports.
    let st = ok(&mut s, "status", Value::Null);
    assert_eq!(st["host"], "codex");

    let old = req(
        &mut s,
        2,
        "initialize",
        json!({"protocolVersion": "2024-11-05"}),
    );
    assert_eq!(old["result"]["protocolVersion"], "2024-11-05");

    let ping = req(&mut s, 3, "ping", Value::Null);
    assert_eq!(ping, json!({"jsonrpc": "2.0", "id": 3, "result": {}}));

    let list = req(&mut s, 4, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 9);
    assert_eq!(list["result"]["tools"], tools());

    let nf = req(&mut s, 5, "resources/list", json!({}));
    assert_eq!(nf["error"]["code"], -32601);
    assert_eq!(nf["error"]["message"], "method not found: resources/list");
    assert!(nf.get("result").is_none());

    // A string id comes back as given; a message without one is a notification.
    let r = s
        .handle(&json!({"jsonrpc": "2.0", "id": "abc", "method": "ping"}))
        .unwrap();
    assert_eq!(r["id"], "abc");
    assert!(
        s.handle(&json!({"jsonrpc": "2.0", "method": "ping"}))
            .is_none()
    );
}

#[test]
fn tool_errors_are_replies_not_failures() {
    let sb = Sandbox::new("errs");
    let mut s = Server::new(sb.root().to_path_buf());
    assert_eq!(err(&mut s, "nope", json!({})), "unknown tool: nope");
    let m = err(&mut s, "status", json!({"bogus": 1}));
    assert!(m.starts_with("status: unknown field `bogus`"), "{m}");
    let m = err(&mut s, "recall", json!({"ids": "not a list"}));
    assert!(m.starts_with("recall: "), "{m}");
    let m = err(&mut s, "record", json!({"kind": "decision"}));
    assert!(m.starts_with("record: missing field `title`"), "{m}");
    let m = err(&mut s, "pack", json!({"tier": "huge"}));
    assert!(m.contains("\"huge\""), "{m}");
    let m = err(&mut s, "plan", json!({"tasks": "x"}));
    assert!(m.starts_with("plan: "), "{m}");
    let m = err(&mut s, "plan", json!({}));
    assert_eq!(m, "plan needs tasks or calls");
    let m = err(&mut s, "verify", json!({}));
    assert!(m.starts_with("verify: missing field `task`"), "{m}");
    let m = err(&mut s, "check", json!({"scope": 3}));
    assert!(m.starts_with("check: "), "{m}");
    let m = err(&mut s, "digest", json!({"since": 1}));
    assert!(m.starts_with("digest: "), "{m}");
    let m = err(
        &mut s,
        "digest",
        json!({"accept": "asm-aaaaaa", "reject": "asm-aaaaaa"}),
    );
    assert_eq!(m, "digest: accept or reject, not both");
    let m = err(&mut s, "recall", json!({"from": "dec-zzzzzz"}));
    assert_eq!(m, "unknown record dec-zzzzzz");

    // Outside a repo every tool says how to start one.
    let bare = std::env::temp_dir().join(format!("ktesio-mcp-srv-bare-{}", std::process::id()));
    let _rm = Rm(bare.clone());
    fs::create_dir_all(bare.join(".git")).unwrap();
    let mut out = Server::new(bare.clone());
    let m = err(&mut out, "status", json!({}));
    assert!(m.contains("ktb init"), "{m}");
}

/// A sandbox and a server that has said hello as Claude Code.
fn claude(name: &str) -> (Sandbox, Server) {
    let sb = Sandbox::new(name);
    let mut s = Server::new(sb.root().to_path_buf());
    req(
        &mut s,
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-code"}}),
    );
    (sb, s)
}

fn decision(s: &mut Server) -> String {
    let dec = ok(
        s,
        "record",
        json!({"kind": "decision", "title": "Transfers post in cents", "body": "Integer cents only.",
               "paths": ["src/ledger.rs"]}),
    );
    assert!(
        dec["path"]
            .as_str()
            .unwrap()
            .starts_with(".ktesio/decisions/")
    );
    let id = dec["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("dec-"));
    id
}

#[test]
fn sync_recall_text_and_pack() {
    let (_sb, mut s) = claude("index");
    let st = ok(&mut s, "status", json!({"left": true}));
    assert_eq!(st["host"], "claude");
    assert!(st.get("next").is_some() && st.get("left").is_some());

    let sync = ok(&mut s, "sync", json!({"full": true}));
    assert!(sync.is_object(), "{sync}");
    let dec_id = decision(&mut s);

    // Text search finds the record; text with no hit and no ids is empty.
    let found = ok(
        &mut s,
        "recall",
        json!({"text": "transfers cents", "limit": 5}),
    );
    let ids: Vec<&str> = found["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&dec_id.as_str()), "{found}");
    let none = ok(&mut s, "recall", json!({"text": "zzzqqq xxyyzz"}));
    assert_eq!(none, json!({"records": []}));
    let by_id = ok(&mut s, "recall", json!({"ids": [dec_id], "full": true}));
    assert_eq!(by_id["records"][0]["body"], "Integer cents only.");

    let pack = ok(
        &mut s,
        "pack",
        json!({"task": "change post_transfer fees", "files": ["src/ledger.rs"], "tier": "fast"}),
    );
    assert!(
        pack["pack"].as_str().unwrap().contains("post_transfer"),
        "{pack}"
    );
}

#[test]
fn plan_verify_and_check() {
    let (_sb, mut s) = claude("plan");
    let dec_id = decision(&mut s);
    let plan = ok(
        &mut s,
        "plan",
        json!({"tasks": [{"goal": "Add a fee to post_transfer", "files": ["src/ledger.rs"], "check": "true"}],
               "calls": [{"text": "Fees round half up", "confidence": 0.9}]}),
    );
    let task = plan["tasks"][0]["id"].as_str().unwrap().to_string();
    assert!(task.starts_with("tsk-"));
    assert_eq!(plan["tasks"][0]["run"], "subagent");
    assert_eq!(plan["tasks"][0]["decisions"], json!([dec_id]));
    assert!(plan["calls"][0]["id"].as_str().unwrap().starts_with("asm-"));

    // status now reads the open slice from the opened store.
    let st = ok(&mut s, "status", json!({}));
    assert!(st.get("next").is_some());
    assert_eq!(st["open"]["assumptions"], 1);

    let v = ok(&mut s, "verify", json!({"task": task, "commit": false}));
    assert!(v.get("next").is_some(), "{v}");

    let chk = ok(&mut s, "check", json!({"scope": "all"}));
    assert!(chk.is_object(), "{chk}");
}

/// The slices a fresh open of the cache on disk sees.
fn slices_on_disk(root: &Path) -> i64 {
    Store::open(root)
        .unwrap()
        .conn
        .query_row("SELECT count(*) FROM slices", [], |r| r.get(0))
        .unwrap()
}

/// int-ed2rw5#ac1: a cache deleted, replaced or turned into a symlink under
/// a running server is opened again, so the next call's run state lands in
/// the file every other ktb reads, not in the one that went away.
#[test]
fn a_deleted_or_replaced_cache_is_opened_again() {
    let (sb, mut s) = claude("reopen");
    let plan = json!({"tasks": [{"goal": "Add a fee to post_transfer", "files": ["src/ledger.rs"], "check": "true"}]});
    ok(&mut s, "plan", plan.clone());
    assert_eq!(slices_on_disk(sb.root()), 1);

    // Deleted, as `rm -rf .ktesio/cache` or `git clean -fdx` leaves it.
    let cache = sb.root().join(".ktesio/cache");
    fs::remove_dir_all(&cache).unwrap();
    ok(&mut s, "plan", plan.clone());
    assert_eq!(
        slices_on_disk(sb.root()),
        1,
        "the slice planned after the delete is on disk"
    );

    // Replaced: the file moved aside with its log, and a new cache made in its place.
    for n in ["index.db", "index.db-wal", "index.db-shm"] {
        let _ = fs::rename(cache.join(n), cache.join(format!("old-{n}")));
    }
    assert_eq!(slices_on_disk(sb.root()), 0, "a new cache");
    ok(&mut s, "plan", plan.clone());
    assert_eq!(
        slices_on_disk(sb.root()),
        1,
        "the slice planned after the swap is in the new file"
    );

    // Turned into a symlink to the same file: its inode still matches, so
    // only the link check sees it. Reopening vets it, which moves the link
    // aside before any other ktb opens the cache.
    #[cfg(unix)]
    {
        for n in ["index.db", "index.db-wal", "index.db-shm"] {
            let _ = fs::rename(cache.join(n), cache.join(format!("linked-{n}")));
        }
        std::os::unix::fs::symlink(cache.join("linked-index.db"), cache.join("index.db")).unwrap();
        ok(&mut s, "plan", plan);
        assert!(
            fs::symlink_metadata(cache.join("index.db.unvetted")).is_ok_and(|m| m.is_symlink()),
            "the server opened the cache again and vetted the link away"
        );
        assert_eq!(slices_on_disk(sb.root()), 1, "the slice is in a new cache");
    }
}

/// int-ed2rw5#ac2: on unix the server keeps parsed records between calls.
/// A second `status` parses nothing again, an edit re-parses only its own
/// kind, and a kind folder that is a symlink is parsed again each call.
#[cfg(unix)]
#[test]
fn parsed_records_are_kept_between_calls() {
    let (sb, mut s) = claude("keep-parsed");
    let first = decision(&mut s);
    for (kind, title) in [
        ("decision", "Refunds post as reversals"),
        ("lesson", "Fees round down"),
    ] {
        ok(
            &mut s,
            "record",
            json!({"kind": kind, "title": title, "body": "Round toward zero."}),
        );
    }
    ok(&mut s, "status", json!({}));
    let base = s.parsed();
    assert!(base >= 3, "the records were parsed: {base}");
    ok(&mut s, "status", json!({}));
    assert_eq!(s.parsed(), base, "a second status parses no record again");

    // An edit to one decision re-parses only that decision, not the other or the lesson.
    let path = sb.root().join(format!(".ktesio/decisions/{first}.md"));
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{text}\nAmounts never go negative.\n")).unwrap();
    ok(&mut s, "status", json!({}));
    assert_eq!(
        s.parsed(),
        base + 1,
        "only the edited decision is parsed again"
    );

    // A kind folder that is a symlink can be pointed at another folder.
    let lessons = sb.root().join(".ktesio/lessons");
    fs::rename(&lessons, sb.root().join(".ktesio/lessons-real")).unwrap();
    std::os::unix::fs::symlink("lessons-real", &lessons).unwrap();
    for _ in 0..2 {
        let before = s.parsed();
        ok(&mut s, "status", json!({}));
        assert!(s.parsed() > before, "a linked kind folder is parsed again");
    }
}

/// int-ed2rw5#ac3: the server reads `ktesio.toml` again on every tool
/// call. A `[verify]` command changed between two calls is the one the
/// second call runs, and a file broken mid-session fails the call, as `ktb`
/// would, until it is fixed.
#[test]
fn ktesio_toml_is_read_again_on_every_call() {
    let (sb, mut s) = claude("reload-config");
    let task = |s: &mut Server, goal: &str| {
        let plan = ok(
            s,
            "plan",
            json!({"tasks": [{"goal": goal, "files": ["src/ledger.rs"], "check": "true"}]}),
        );
        plan["tasks"][0]["id"].as_str().unwrap().to_string()
    };
    let set = |verify: &str| {
        fs::write(
            sb.root().join("ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"{verify}\"]\n"),
        )
        .unwrap();
    };
    set("touch first.ran");
    let one = task(&mut s, "Add a fee to post_transfer");
    ok(&mut s, "verify", json!({"task": one, "commit": false}));
    assert!(
        sb.root().join("first.ran").exists(),
        "the first command ran"
    );

    set("touch second.ran");
    let two = task(&mut s, "Round the fee down");
    ok(&mut s, "verify", json!({"task": two, "commit": false}));
    assert!(
        sb.root().join("second.ran").exists(),
        "the second call ran the command the edit set"
    );

    fs::write(sb.root().join("ktesio.toml"), "[verify\n").unwrap();
    let m = err(&mut s, "status", json!({}));
    assert!(m.contains("ktesio.toml"), "{m}");
    let m = err(&mut s, "status", json!({}));
    assert!(m.contains("ktesio.toml"), "still broken: {m}");
    set("true");
    ok(&mut s, "status", json!({}));
}

#[test]
fn digest_and_settling_assumptions() {
    let (_sb, mut s) = claude("digest-tool");
    let asm = ok(
        &mut s,
        "record",
        json!({"kind": "assumption", "title": "Fees round half up", "body": "", "confidence": 0.7, "leash": 2}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let dig = ok(&mut s, "digest", json!({"peek": true}));
    assert!(dig.is_object(), "{dig}");
    let acc = ok(&mut s, "digest", json!({"accept": asm, "note": "fine"}));
    assert!(acc.is_object(), "{acc}");
    let st = ok(&mut s, "status", Value::Null);
    assert_eq!(st["open"]["assumptions"], 0, "accepting settles it");
    let m = err(&mut s, "digest", json!({"reject": "asm-zzzzzz"}));
    assert!(!m.is_empty());
}

#[test]
fn digest_or_settle_directly() {
    let sb = Sandbox::new("digest");
    let repo = Repo::new(sb.root());
    let cfg = Config::load(sb.root()).unwrap();
    let mut store = Store::open(sb.root()).unwrap();
    let asm = ktesio_model::record(
        &repo,
        ktesio_model::RecordArgs {
            kind: ktesio_model::Kind::Assumption,
            title: "Fees are flat".into(),
            confidence: Some(0.6),
            leash: Some(2),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let both = digest_or_settle(
        &repo,
        &cfg,
        &mut store,
        DigestIn {
            accept: Some(asm.clone()),
            reject: Some(asm.clone()),
            ..Default::default()
        },
    );
    assert!(matches!(both, Err(ktesio_model::Error::Usage(m)) if m.contains("not both")));
    let out = digest_or_settle(
        &repo,
        &cfg,
        &mut store,
        DigestIn {
            reject: Some(asm.clone()),
            note: "fees vary".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(out.is_object(), "{out}");
    let d = digest_or_settle(&repo, &cfg, &mut store, DigestIn::default()).unwrap();
    assert!(d.is_object(), "{d}");
}
