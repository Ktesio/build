//! A session that works in a git worktree while its host started `ktb mcp`
//! in the main checkout: tool calls act on the checkout the client names as
//! its first MCP root (int-rs4tbk).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A main checkout with Ktesio Build initialised and one commit, and a
    /// worktree of it on branch `feature` in a folder whose name has a space.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-roots-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("main")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        let o = r.ktb(&r.main(), &["init", "--host", "claude", "--json"], "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let cfg = std::fs::read_to_string(r.main().join("ktesio.toml")).unwrap();
        std::fs::write(
            r.main().join("ktesio.toml"),
            format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n"),
        )
        .unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let wt = r.wt();
        r.git(&[
            "worktree",
            "add",
            "-q",
            wt.to_str().unwrap(),
            "-b",
            "feature",
        ]);
        r
    }
    fn main(&self) -> PathBuf {
        self.dir.join("main")
    }
    fn wt(&self) -> PathBuf {
        self.dir.join("work tree")
    }
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.main())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn cmd(&self, cwd: &Path, args: &[&str]) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn ktb(&self, cwd: &Path, args: &[&str], stdin: &str) -> Output {
        let mut child = self.cmd(cwd, args).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// `ktb status --json` run from `cwd`.
    fn status(&self, cwd: &Path) -> Value {
        let o = self.ktb(cwd, &["status", "--json"], "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb mcp` started in the main checkout, as Claude Code starts a
    /// project server for a session in one of its worktrees.
    fn server(&self, roots: Roots) -> Server {
        let mut child = self.cmd(&self.main(), &["mcp"]).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in stdout.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut s = Server {
            child,
            stdin,
            rx,
            roots,
            asked: 0,
            id: 0,
        };
        let caps = match s.roots {
            Roots::None => json!({}),
            _ => json!({ "roots": { "listChanged": true } }),
        };
        let init = s.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": caps,
                "clientInfo": { "name": "claude-code" }
            }),
        );
        assert!(init.get("result").is_some(), "{init}");
        s.write(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        s
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What the test client does with roots.
enum Roots {
    /// It doesn't offer them.
    None,
    /// It offers them and answers `roots/list` with these folders.
    Answer(Vec<PathBuf>),
    /// It offers them and never answers.
    Silent,
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    roots: Roots,
    /// `roots/list` questions the server sent.
    asked: usize,
    id: u64,
}

/// A folder as a `file://` URI, the way Node's `pathToFileURL` writes it.
fn uri(p: &Path) -> String {
    let mut s = String::from("file://");
    for b in p.to_str().unwrap().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

impl Server {
    fn write(&mut self, v: &Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }
    /// Send a request and wait for its reply, answering `roots/list` as
    /// `roots` says on the way.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("no reply to {method}"));
            let msg: Value = serde_json::from_str(&line).unwrap();
            if msg["method"] == "roots/list" {
                self.asked += 1;
                if let Roots::Answer(dirs) = &self.roots {
                    let roots: Vec<Value> = dirs.iter().map(|d| json!({ "uri": uri(d) })).collect();
                    let reply =
                        json!({ "jsonrpc": "2.0", "id": msg["id"], "result": { "roots": roots } });
                    self.write(&reply);
                }
                continue;
            }
            if msg["id"] == json!(id) {
                return msg;
            }
        }
    }
    /// Call a tool; the text items after its JSON.
    fn notes(&mut self, name: &str, args: Value) -> Vec<String> {
        let r = self.request("tools/call", json!({ "name": name, "arguments": args }));
        assert_ne!(r["result"]["isError"], json!(true), "{r}");
        let items = r["result"]["content"].as_array().unwrap();
        items[1..]
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_string())
            .collect()
    }
    /// Call a tool; its reply parsed, and whether it is an error.
    fn call(&mut self, name: &str, args: Value) -> (Value, bool) {
        let r = self.request("tools/call", json!({ "name": name, "arguments": args }));
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        let v = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
        (v, r["result"]["isError"] == json!(true))
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (v, err) = self.call(name, args);
        assert!(!err, "{name}: {v}");
        v
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn records(root: &Path, kind: &str) -> usize {
    std::fs::read_dir(root.join(".ktesio").join(kind)).map_or(0, |d| {
        d.filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "md"))
        })
        .count()
    })
}

/// int-rs4tbk#ac1, int-rs4tbk#ac2: the server runs in the main
/// checkout and the client's first root is the worktree (Claude Code lists
/// the session's folder first, then its added folders): `record`, `sync`
/// and `status` act on the worktree, and the main checkout is left as it was.
#[test]
fn tools_act_on_the_worktree_the_client_names() {
    let r = Repo::new("named");
    let mut s = r.server(Roots::Answer(vec![r.wt(), r.main()]));
    let out = s.ok(
        "record",
        json!({
            "kind": "assumption", "title": "Worktree assumption",
            "body": "Made in the worktree.", "confidence": 0.8, "leash": 2
        }),
    );
    let path = out["path"].as_str().unwrap();
    assert!(r.wt().join(path).is_file(), "{out}");
    assert_eq!(records(&r.wt(), "assumptions"), 1);
    assert_eq!(records(&r.main(), "assumptions"), 0, "nothing in main");
    s.ok("sync", json!({}));
    let st = s.ok("status", json!({}));
    assert_eq!(st["open"]["assumptions"], 1, "{st}");
    assert!(st["synced"].is_string(), "{st}");
    // The command line in each checkout agrees.
    let wt = r.status(&r.wt());
    assert_eq!(wt["synced"], st["synced"], "{wt}");
    assert_eq!(wt["open"]["assumptions"], 1);
    let main = r.status(&r.main());
    assert_eq!(main["open"]["assumptions"], 0, "{main}");
    assert!(main["synced"].is_null(), "{main}");
    assert!(s.asked >= 3, "asked once per call: {}", s.asked);
}

/// int-rs4tbk#ac3: `verify` with commit commits on the worktree's
/// branch, not on the main checkout's.
#[test]
fn verify_commits_in_the_worktree() {
    let r = Repo::new("verify");
    std::fs::write(r.wt().join("a.txt"), "change\n").unwrap();
    r.git(&["-C", r.wt().to_str().unwrap(), "add", "a.txt"]);
    let mut s = r.server(Roots::Answer(vec![r.wt(), r.main()]));
    let v = s.ok(
        "verify",
        json!({
            "task": "add a.txt", "commit": true, "tracked": true,
            "message": "feat: add a.txt"
        }),
    );
    assert!(v["sha"].is_string(), "{v}");
    assert_eq!(
        r.git(&["log", "-1", "--format=%s", "feature"]).trim(),
        "feat: add a.txt"
    );
    assert_eq!(r.git(&["log", "-1", "--format=%s", "HEAD"]).trim(), "start");
    assert!(!r.main().join("a.txt").exists());
}

/// int-rs4tbk#ac4: a root in a git checkout with no ktesio.toml is
/// still the session's checkout: calls fail there, naming the folder, and
/// write nothing to the server's checkout.
#[test]
fn a_root_without_ktesio_is_refused_not_redirected() {
    let r = Repo::new("bare");
    let other = r.dir.join("other");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    let mut s = r.server(Roots::Answer(vec![other.clone(), r.main()]));
    let (msg, err) = s.call(
        "record",
        json!({ "kind": "decision", "title": "Lost", "body": "Nowhere." }),
    );
    assert!(err, "{msg}");
    let msg = msg.as_str().unwrap();
    assert!(msg.contains("this session's folder"), "{msg}");
    assert!(msg.contains("no ktesio.toml"), "{msg}");
    assert_eq!(records(&r.main(), "decisions"), 0);
    // A root outside any checkout is passed over for the next one.
    let mut s = r.server(Roots::Answer(vec![r.dir.join("home"), r.wt()]));
    s.ok(
        "record",
        json!({ "kind": "decision", "title": "Found", "body": "In the worktree." }),
    );
    assert_eq!(records(&r.wt(), "decisions"), 1);
    assert_eq!(records(&r.main(), "decisions"), 0);
}

/// int-rs4tbk#ac5: a client that offers no roots, or never answers,
/// keeps the server's own folder; a silent one is asked only once, and the
/// first reply and each `status` say which folder the calls acted on.
#[test]
fn without_roots_the_server_folder_stays() {
    let r = Repo::new("none");
    let mut s = r.server(Roots::None);
    s.ok(
        "record",
        json!({ "kind": "decision", "title": "Here", "body": "Main." }),
    );
    assert_eq!(s.asked, 0);
    assert_eq!(records(&r.main(), "decisions"), 1);
    let mut s = r.server(Roots::Silent);
    let first = s.notes(
        "record",
        json!({ "kind": "decision", "title": "Still here", "body": "Main." }),
    );
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(
        first[0].starts_with("The client did not answer roots/list, so this call acted on "),
        "{first:?}"
    );
    assert!(
        first[0].contains("main, where this ktesio server started"),
        "{first:?}"
    );
    assert!(s.notes("recall", json!({ "kind": "decision" })).is_empty());
    assert_eq!(s.notes("status", json!({})).len(), 1);
    assert_eq!(s.asked, 1, "not asked again after no answer");
    assert_eq!(records(&r.main(), "decisions"), 2);
    assert_eq!(records(&r.wt(), "decisions"), 0);
}

/// int-rs4tbk#ac1, int-rs4tbk#ac5: the client is asked before every call,
/// so a session that moves into a worktree (Claude Code's EnterWorktree
/// sends no list_changed) is followed; once it has answered, a missed
/// answer keeps the last one rather than the server's folder.
#[test]
fn each_call_follows_the_session() {
    let r = Repo::new("moves");
    let mut s = r.server(Roots::Answer(vec![r.main()]));
    s.ok(
        "record",
        json!({ "kind": "decision", "title": "Before", "body": "In main." }),
    );
    assert_eq!(records(&r.main(), "decisions"), 1);
    s.roots = Roots::Answer(vec![r.wt(), r.main()]);
    s.ok(
        "record",
        json!({ "kind": "decision", "title": "After", "body": "In the worktree." }),
    );
    assert_eq!(records(&r.wt(), "decisions"), 1);
    s.roots = Roots::Silent;
    let notes = s.notes(
        "record",
        json!({ "kind": "decision", "title": "Missed", "body": "Still the worktree." }),
    );
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(records(&r.wt(), "decisions"), 2);
    assert_eq!(records(&r.main(), "decisions"), 1);
    s.roots = Roots::Answer(vec![r.wt()]);
    s.ok("status", json!({}));
    assert_eq!(s.asked, 4, "asked again after a miss");
}
