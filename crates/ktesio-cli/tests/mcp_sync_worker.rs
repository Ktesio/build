//! `ktb mcp` runs `sync` on the worker thread: the reader thread answers
//! other requests while a sync waits on a slow model download. A fake `curl`
//! first on PATH is that download. Driven over stdio as a host does.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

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
/// download are answered before it; a write sent meanwhile runs after it.
#[test]
fn other_requests_are_answered_while_a_sync_downloads() {
    let r = Repo::new("slow");
    let mut m = r.mcp();
    m.tool(1, "sync", json!({}));
    let t0 = Instant::now();
    while !r.dir.join("fetching").exists() {
        assert!(t0.elapsed() < PATIENCE, "the sync fetched nothing");
        std::thread::sleep(Duration::from_millis(20));
    }
    m.tool(
        2,
        "record",
        json!({"kind":"decision","title":"Sent during a sync","body":"Runs after it."}),
    );
    m.send(json!({"jsonrpc":"2.0","id":3,"method":"ping"}));
    m.tool(4, "status", json!({}));
    m.tool(5, "pack", json!({"task":"alpha"}));
    m.tool(6, "recall", json!({"text":"alpha"}));
    m.reply(6);
    assert_eq!(m.ids(), [3, 4, 5, 6], "only these while it downloads");

    std::fs::write(r.dir.join("go"), "").unwrap();
    let sync: Value = serde_json::from_str(&m.reply(1)).unwrap();
    let e = sync["embeddings"].as_str().unwrap();
    assert!(e.starts_with("off (fetch https://ktesio.invalid/"), "{e}");
    m.reply(2);
    assert_eq!(m.ids(), [3, 4, 5, 6, 1, 2]);
}
