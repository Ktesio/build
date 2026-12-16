//! `ktb mcp` runs `sync` on the worker thread: the reader thread answers
//! other requests while a sync waits on a slow model download or writes the
//! index. A fake `curl` first on PATH is that download, and a transaction
//! this test holds is that write. Driven over stdio as a host does.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

/// How long a reply that should come may take on a loaded CI runner.
const PATIENCE: Duration = Duration::from_secs(60);

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo with the default model, and a `curl` that says it started
    /// (`fetching`) and fails once `go` is there.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-mcp-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/src", "home", "bin"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        let at = r.dir.display();
        exe::write_exe(
            r.dir.join("bin/curl"),
            format!(
                "#!/bin/sh\ntouch '{at}/fetching'\nwhile [ -d '{at}' ] && [ ! -f '{at}/go' ]; do sleep 0.1; done\necho 'curl: (28) Connection timed out' >&2\nexit 28\n"
            ),
        );
        std::fs::write(r.dir.join("repo/ktesio.toml"), "").unwrap();
        std::fs::write(r.dir.join("repo/src/a.rs"), "pub fn alpha_one() {}\n").unwrap();
        let o = Command::new("git")
            .args(["init", "-q"])
            .current_dir(r.dir.join("repo"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        r
    }

    /// Take the index's write lock, as a sync does for as long as it writes.
    fn write_lock(&self) -> Connection {
        let c = Connection::open(self.dir.join("repo/.ktesio/cache/index.db")).unwrap();
        c.execute_batch("BEGIN IMMEDIATE").unwrap();
        c
    }

    /// Wait until the fake curl or a check made the file `name`.
    fn started(&self, name: &str) {
        let t0 = Instant::now();
        while !self.dir.join(name).exists() {
            assert!(t0.elapsed() < PATIENCE, "no {name}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn write(&self, rel: &str, text: &str) {
        std::fs::write(self.dir.join(rel), text).unwrap();
    }

    fn mcp(&self) -> Mcp {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![self.dir.join("bin")];
        dirs.extend(std::env::split_paths(&path));
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .arg("mcp")
            .current_dir(self.dir.join("repo"))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("kh"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_HF_ENDPOINT", "https://ktesio.invalid")
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Mcp {
            child,
            stdin,
            lines,
            seen: Vec::new(),
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // The fake curl ends once its folder is gone.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A running `ktb mcp`, killed when the test ends, failing or not.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    /// Every reply read so far, in arrival order.
    seen: Vec<Value>,
}

impl Mcp {
    fn send(&mut self, v: Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }
    fn tool(&mut self, id: i64, name: &str, args: Value) {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}));
    }
    /// The reply to `id`, as its text: an error reply fails the test.
    fn reply(&mut self, id: i64) -> String {
        let t0 = Instant::now();
        loop {
            if let Some(v) = self.seen.iter().find(|v| v["id"] == id) {
                assert!(v["result"]["isError"] != true, "{v}");
                let text = v["result"]["content"][0]["text"].as_str();
                return text.unwrap_or_default().to_string();
            }
            let wait = PATIENCE.saturating_sub(t0.elapsed());
            let line = self
                .lines
                .recv_timeout(wait)
                .unwrap_or_else(|e| panic!("no reply to {id} ({e}); so far {:?}", self.ids()));
            self.seen.push(serde_json::from_str(&line).unwrap());
        }
    }
    fn ids(&self) -> Vec<i64> {
        self.seen.iter().filter_map(|v| v["id"].as_i64()).collect()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// int-6215cs#ac3: a ping and the read tools sent while a sync waits on a
/// download are answered before it; a write and a verify sent meanwhile run
/// after it, in the order sent.
#[test]
fn other_requests_are_answered_while_a_sync_downloads() {
    let r = Repo::new("slow");
    let mut m = r.mcp();
    m.tool(1, "sync", json!({}));
    r.started("fetching");
    m.tool(
        2,
        "record",
        json!({"kind":"decision","title":"Sent during a sync","body":"Runs after it."}),
    );
    m.send(json!({"jsonrpc":"2.0","id":3,"method":"ping"}));
    m.tool(4, "status", json!({}));
    m.tool(5, "pack", json!({"task":"alpha"}));
    m.tool(6, "recall", json!({"text":"alpha"}));
    m.tool(7, "verify", json!({"task":"alpha"}));
    m.send(json!({"jsonrpc":"2.0","id":8,"method":"ping"}));
    m.reply(8);
    assert_eq!(m.ids(), [3, 4, 5, 6, 8], "only these while it downloads");

    std::fs::write(r.dir.join("go"), "").unwrap();
    let sync: Value = serde_json::from_str(&m.reply(1)).unwrap();
    let e = sync["embeddings"].as_str().unwrap();
    assert!(e.starts_with("off (fetch https://ktesio.invalid/"), "{e}");
    m.reply(7);
    assert_eq!(m.ids(), [3, 4, 5, 6, 8, 1, 2, 7]);
}

/// int-6215cs#ac3: a sync sent while a verify runs its checks is taken, waits
/// for that verify, and holds up no other request.
#[test]
fn a_sync_sent_during_a_verify_runs_after_it() {
    let r = Repo::new("verify");
    let at = r.dir.display();
    r.write(
        "repo/wait.sh",
        &format!(
            "touch '{at}/checking'\nwhile [ -d '{at}' ] && [ ! -f '{at}/go' ]; do sleep 0.1; done\n"
        ),
    );
    r.write(
        "repo/ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"sh wait.sh\"]\n",
    );
    let mut m = r.mcp();
    m.tool(1, "verify", json!({"task":"alpha"}));
    r.started("checking");
    m.tool(2, "sync", json!({}));
    m.tool(3, "pack", json!({"task":"alpha"}));
    m.send(json!({"jsonrpc":"2.0","id":4,"method":"ping"}));
    m.reply(4);
    assert_eq!(m.ids(), [3, 4], "only these while the check runs");
    r.write("go", "");
    let sync: Value = serde_json::from_str(&m.reply(2)).unwrap();
    assert_eq!(sync["embeddings"], "off (off in ktesio.toml)");
    assert_eq!(m.ids(), [3, 4, 1, 2]);
}

/// int-6215cs#ac3: while a sync writes for longer than a ktb waits for the
/// index, the read tools answer from the index as it is and say so, and the
/// sync itself waits its turn.
#[test]
fn read_tools_answer_while_a_sync_writes() {
    let r = Repo::new("write");
    r.write("repo/ktesio.toml", "[index]\nmodel = \"off\"\n");
    let mut m = r.mcp();
    m.tool(1, "sync", json!({}));
    m.reply(1);

    r.write("repo/src/b.rs", "pub fn beta_two() {}\n");
    let lock = r.write_lock();
    let t0 = Instant::now();
    m.tool(2, "sync", json!({}));
    m.tool(3, "pack", json!({"task":"alpha"}));
    m.tool(4, "recall", json!({"text":"alpha"}));
    m.tool(5, "status", json!({}));
    m.tool(6, "check", json!({}));
    m.send(json!({"jsonrpc":"2.0","id":7,"method":"ping"}));
    m.reply(7);
    assert_eq!(m.ids(), [1, 3, 4, 5, 6, 7], "only these while it writes");
    for id in [3, 4, 6] {
        let v: Value = serde_json::from_str(&m.reply(id)).unwrap();
        let w = v["warning"].as_str().unwrap_or_default();
        assert_eq!(
            w, "another sync is writing the index, so the index was kept as it was",
            "{v}"
        );
    }
    assert!(m.reply(3).contains("alpha_one"));

    // Longer than the 10 s any other command waits.
    std::thread::sleep(Duration::from_secs(11).saturating_sub(t0.elapsed()));
    drop(lock);
    let sync: Value = serde_json::from_str(&m.reply(2)).unwrap();
    assert_eq!(sync["files"], 1, "{sync}");
    m.tool(8, "pack", json!({"task":"beta two"}));
    let fresh = m.reply(8);
    assert!(fresh.contains("beta_two"), "{fresh}");
    assert!(!fresh.contains("another sync"), "{fresh}");
}

/// int-6215cs#ac3: a read tool that has no index to answer from yet runs once
/// the first sync is done, and holds up no other request until then.
#[test]
fn a_read_with_nothing_indexed_waits_for_the_first_sync() {
    let r = Repo::new("first");
    r.write("repo/ktesio.toml", "[index]\nmodel = \"off\"\n");
    drop(ktesio_store::Store::open(&r.dir.join("repo")).unwrap());
    let lock = r.write_lock();
    let mut m = r.mcp();
    m.tool(1, "sync", json!({}));
    m.tool(2, "pack", json!({"task":"alpha"}));
    m.tool(3, "status", json!({}));
    m.reply(3);
    assert_eq!(m.ids(), [3], "only status while the first sync writes");
    drop(lock);
    let pack = m.reply(2);
    assert!(pack.contains("alpha_one"), "{pack}");
    assert_eq!(m.ids(), [3, 1, 2]);
}
