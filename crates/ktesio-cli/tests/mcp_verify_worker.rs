//! `ktb mcp` runs `verify` on a worker thread: the reader thread answers
//! other requests while a check runs, a second verify is refused, write
//! tools queue behind it, and `notifications/cancelled` stops it. Driven
//! over stdio as a host does.
#![cfg(unix)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How long a reply that should come may take on a loaded CI runner.
const PATIENCE: Duration = Duration::from_secs(60);

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo whose one check writes its process group to `pg` beside
    /// the repo, then runs `rest`; and a change to verify.
    fn new(name: &str, rest: &str) -> Repo {
        Repo::with(name, rest, "")
    }
    /// [`Repo::new`] with more `[verify]` settings.
    fn with(name: &str, rest: &str, verify: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-mcp-worker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        let o = r
            .cmd(&["init", "--host", "claude", "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let check = format!("echo $$ > {}; {rest}", r.pg_file().display());
        r.put(
            "ktesio.toml",
            &format!(
                "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\ntimeout_s = 300\n{verify}"
            ),
        );
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r.put("src/a.txt", "two\n");
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn pg_file(&self) -> PathBuf {
        self.dir.join("pg")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    /// ktb in the repo, with a clean environment.
    fn cmd(&self, args: &[&str]) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }
    /// The check's process group, once it has started.
    fn group(&self) -> i32 {
        self.group_after(0)
    }
    /// The process group of a check other than the one in group `old`.
    fn group_after(&self, old: i32) -> i32 {
        let t0 = Instant::now();
        loop {
            if let Some(n) = std::fs::read_to_string(self.pg_file())
                .ok()
                .and_then(|t| t.trim().parse().ok())
                .filter(|n| *n != old)
            {
                return n;
            }
            assert!(t0.elapsed() < PATIENCE, "the check never started");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // A failed run leaves the check behind: end its group here.
        if let Ok(t) = std::fs::read_to_string(self.pg_file()) {
            let _ = Command::new("kill")
                .args(["-s", "KILL", "--", &format!("-{}", t.trim())])
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Some process of group `pg` is still alive.
fn alive(pg: i32) -> bool {
    exists(&format!("-{pg}"))
}

/// `kill -0` reaches `target`, a pid or minus a process group.
fn exists(target: &str) -> bool {
    Command::new("kill")
        .args(["-0", "--", target])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// A running `ktb mcp`, killed when the test ends, failing or not.
struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    /// Every reply read so far, in arrival order.
    seen: Vec<Value>,
}

impl Mcp {
    fn start(r: &Repo) -> Mcp {
        let mut child = r
            .cmd(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut m = Mcp {
            child,
            stdin,
            lines,
            seen: Vec::new(),
        };
        m.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}));
        m.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        m.reply(1);
        m
    }
    fn send(&mut self, v: Value) {
        let s = self.stdin.as_mut().unwrap();
        writeln!(s, "{v}").unwrap();
        s.flush().unwrap();
    }
    fn tool(&mut self, id: i64, name: &str, args: Value) {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}));
    }
    /// Read replies until the one with `id`. Each line must be one whole
    /// JSON-RPC message: int-r8rhdc#ac5.
    fn reply(&mut self, id: i64) -> Value {
        let t0 = Instant::now();
        loop {
            if let Some(v) = self.seen.iter().find(|v| v["id"] == id) {
                return v.clone();
            }
            let wait = PATIENCE.saturating_sub(t0.elapsed());
            match self.lines.recv_timeout(wait) {
                Ok(line) => {
                    let v: Value = serde_json::from_str(&line)
                        .unwrap_or_else(|e| panic!("not one JSON message ({e}): {line}"));
                    // A batch's replies come as one array.
                    let all = match v {
                        Value::Array(a) => a,
                        v => vec![v],
                    };
                    for v in all {
                        assert_eq!(v["jsonrpc"], "2.0", "{line}");
                        self.seen.push(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!(
                    "no reply to request {id} within {PATIENCE:?}; replies so far: {:?}",
                    self.ids()
                ),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("ktb mcp closed stdout before replying to {id}")
                }
            }
        }
    }
    /// The ids of the replies read so far, in arrival order.
    fn ids(&self) -> Vec<i64> {
        self.seen.iter().filter_map(|v| v["id"].as_i64()).collect()
    }
    fn arrived(&self, id: i64) -> usize {
        self.ids().iter().position(|i| *i == id).unwrap()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The tool reply's first text, and whether it is an error.
fn text(reply: &Value) -> (bool, String) {
    let r = &reply["result"];
    (
        r["isError"] == true,
        r["content"][0]["text"].as_str().unwrap_or("").to_string(),
    )
}

/// int-r8rhdc#ac1: `pack` and `status` sent while a verify's check runs
/// are answered before the verify, while the check is still running.
/// int-r8rhdc#ac2: a second verify then gets "verify already running" at
/// once, and the first still replies. int-r8rhdc#ac3: `record` and `plan`
/// sent meanwhile run after the verify, in arrival order, each reply with
/// its own id, and the reader thread sees the record the worker wrote.
#[test]
fn other_requests_are_answered_while_verify_runs() {
    let r = Repo::new(
        "order",
        "while [ ! -f ../go ]; do sleep 0.1; done; echo checked",
    );
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    let pg = r.group();
    m.tool(3, "pack", json!({"task":"Change a"}));
    m.tool(4, "status", json!({}));
    m.tool(5, "verify", json!({"task":"Change a again"}));
    m.tool(
        6,
        "record",
        json!({"kind":"decision","title":"Worker thread ordering","body":"Queued behind verify."}),
    );
    m.tool(
        7,
        "plan",
        json!({"tasks":[{"goal":"Change b","files":["src/a.txt"]}]}),
    );
    let (bad, t) = text(&m.reply(3));
    assert!(!bad, "pack: {t}");
    let (bad, t) = text(&m.reply(4));
    assert!(!bad, "status: {t}");
    let (bad, busy) = text(&m.reply(5));
    assert!(bad, "{busy}");
    assert!(
        busy.starts_with("verify already running (request 2)"),
        "{busy}"
    );
    assert!(alive(pg), "the check ended before the other replies came");
    assert_eq!(m.ids(), [1, 3, 4, 5], "nothing else replies while it runs");
    // Let the check finish.
    std::fs::write(r.dir.join("go"), "").unwrap();
    let (bad, v) = text(&m.reply(2));
    assert!(!bad, "verify: {v}");
    let v: Value = serde_json::from_str(&v).unwrap();
    assert!(v["ran"][0]["ok"] == true, "{v}");
    let (bad, rec) = text(&m.reply(6));
    assert!(!bad, "record: {rec}");
    m.reply(7);
    assert!(
        m.arrived(2) < m.arrived(6),
        "record before verify: {:?}",
        m.ids()
    );
    assert!(
        m.arrived(6) < m.arrived(7),
        "plan before record: {:?}",
        m.ids()
    );
    // The reader thread's kept records see what the worker wrote.
    let id = serde_json::from_str::<Value>(&rec).unwrap()["id"].clone();
    m.tool(8, "recall", json!({ "ids": [id] }));
    let (bad, found) = text(&m.reply(8));
    assert!(!bad && found.contains("Worker thread ordering"), "{found}");
    std::fs::remove_file(r.pg_file()).unwrap();
}

/// int-r8rhdc#ac4: `notifications/cancelled` for the running verify's id
/// ends its check's process group well before the check's sleep would,
/// and the verify replies with a cancelled error; a cancel naming another
/// id changes nothing, and the session goes on.
#[test]
fn a_cancelled_verify_ends_its_check() {
    let r = Repo::new("cancel", "sleep 120");
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    let pg = r.group();
    m.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":99}}));
    m.tool(3, "status", json!({}));
    m.reply(3);
    assert!(alive(pg), "a cancel for another request ended the check");
    let sent = Instant::now();
    m.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2,"reason":"user"}}));
    let (bad, t) = text(&m.reply(2));
    while alive(pg) {
        // The check would sleep 120 s; generous for a loaded runner.
        assert!(
            sent.elapsed() < Duration::from_secs(10),
            "check group lives on"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_file(r.pg_file()).unwrap();
    assert!(bad, "{t}");
    assert!(t.starts_with("verify cancelled: "), "{t}");
    assert!(t.ends_with(": cancelled"), "{t}");
    // The session takes the next request, a new verify included.
    m.tool(4, "status", json!({}));
    assert!(!text(&m.reply(4)).0);
    m.tool(5, "verify", json!({"task":"Change a"}));
    let pg = r.group();
    m.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":5}}));
    assert!(text(&m.reply(5)).1.starts_with("verify cancelled: "));
    let t0 = Instant::now();
    while alive(pg) {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "check group lives on"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_file(r.pg_file()).unwrap();
    assert_eq!(m.ids(), [1, 3, 2, 4, 5]);
}

/// Wait until no process of group `pg` is left. The check would sleep far
/// longer than the bound, which is generous for a loaded runner.
fn gone(pg: i32) {
    gone_target(&format!("-{pg}"));
}

fn gone_target(target: &str) {
    let t0 = Instant::now();
    while exists(target) {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "check group lives on"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn cancel(id: i64) -> Value {
    json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id}})
}

/// int-r8rhdc#ac1: a JSON-RPC batch sent while a verify runs is answered
/// at once, and so is what follows it. int-r8rhdc#ac4: a cancel sent
/// after the batch, or inside one, still ends the check. int-r8rhdc#ac3:
/// a write in a batch waits for the verify, and the batch's replies come
/// in one array after it.
#[test]
fn a_batch_during_verify_holds_back_neither_replies_nor_a_cancel() {
    let r = Repo::new("batch", "sleep 120");
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    let pg = r.group();
    m.send(json!([
        {"jsonrpc":"2.0","id":3,"method":"ping"},
        {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"status","arguments":{}}}
    ]));
    m.tool(5, "status", json!({}));
    m.reply(3);
    assert!(!text(&m.reply(4)).0);
    m.reply(5);
    assert!(alive(pg), "the check ended before the batch was answered");
    m.send(cancel(2));
    let (bad, t) = text(&m.reply(2));
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    gone(pg);
    // A cancel inside a batch, beside a write that waits for the verify.
    m.tool(6, "verify", json!({"task":"Change a"}));
    let pg = r.group_after(pg);
    m.send(json!([
        cancel(6),
        {"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"record","arguments":{"kind":"decision","title":"Batched record","body":"After the verify."}}},
        {"jsonrpc":"2.0","id":8,"method":"ping"}
    ]));
    let (bad, t) = text(&m.reply(6));
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    gone(pg);
    let (bad, rec) = text(&m.reply(7));
    assert!(!bad, "record: {rec}");
    m.reply(8);
    std::fs::remove_file(r.pg_file()).unwrap();
    assert_eq!(m.ids()[..5], [1, 3, 4, 5, 2]);
    assert!(m.arrived(6) < m.arrived(7) && m.arrived(6) < m.arrived(8));
}

/// int-r8rhdc#ac2 and int-r8rhdc#ac4: a verify sent right after a cancel
/// is taken, not refused as already running, and runs once the cancelled
/// one has stopped.
#[test]
fn a_verify_sent_after_a_cancel_is_taken() {
    let r = Repo::new("retry", "sleep 120");
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    let pg = r.group();
    m.send(cancel(2));
    m.tool(3, "verify", json!({"task":"Change a"}));
    let (bad, t) = text(&m.reply(2));
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    gone(pg);
    let pg = r.group_after(pg);
    assert!(m.seen.iter().all(|v| v["id"] != 3), "{:?}", m.seen);
    m.send(cancel(3));
    let (bad, t) = text(&m.reply(3));
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    gone(pg);
    std::fs::remove_file(r.pg_file()).unwrap();
}

/// int-r8rhdc#ac4: a verify cancelled once its checks are behind it (all
/// cached here) commits nothing and replies with a cancelled error.
#[test]
fn a_verify_cancelled_after_its_checks_commits_nothing() {
    let r = Repo::new("cached", "true");
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    let (bad, t) = text(&m.reply(2));
    assert!(!bad, "{t}");
    m.tool(3, "verify", json!({"task":"Change a","commit":true}));
    // Long enough for the worker to start it, far shorter than a verify.
    std::thread::sleep(Duration::from_millis(20));
    m.send(cancel(3));
    let (bad, t) = text(&m.reply(3));
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    let o = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(r.root())
        .output()
        .unwrap();
    std::fs::remove_file(r.pg_file()).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "1",
        "it committed"
    );
}

/// int-r8rhdc#ac4: with `detach = false` the check has no group of its
/// own, so the cancelled error says what it started may still run.
#[test]
fn a_cancel_with_detach_off_says_what_may_run_on() {
    let r = Repo::with("nodetach", "sleep 120", "detach = false\n");
    let mut m = Mcp::start(&r);
    m.tool(2, "verify", json!({"task":"Change a"}));
    // The shell's pid: it runs `sleep` in its place.
    let pid = r.group();
    m.send(cancel(2));
    let (bad, t) = text(&m.reply(2));
    gone_target(&pid.to_string());
    std::fs::remove_file(r.pg_file()).unwrap();
    assert!(bad && t.starts_with("verify cancelled: "), "{t}");
    assert!(t.contains("detach is off"), "{t}");
}
