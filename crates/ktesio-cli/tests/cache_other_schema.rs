//! Issue #187: two `ktb` versions on one checkout. One had the cache open
//! (a verify running its check, an MCP server) while the other rebuilt the
//! index for its own schema. The first then failed writing to tables of the
//! other shape, and in verify that error replaced the reply after the
//! commit had landed.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build initialised and synced.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-i187-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap_or_default();
        r.put(
            "ktesio.toml",
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n"),
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/decisions/dec-abc234.md",
            "+++\nid = \"dec-abc234\"\nkind = \"decision\"\ntitle = \"Widgets change on save\"\ncreated = \"2026-12-01\"\n+++\n\nA widget changes when saved.\n",
        );
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r.ok(&["sync", "--json"], "");
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.cmd(args).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// Run, require success, parse stdout as JSON.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// Plan one task on `src/a.txt` and change it; the task's id.
    fn task(&self) -> String {
        let p = self.ok(
            &["plan", "--json"],
            &json!({"tasks": [{"goal": "change a", "files": ["src/a.txt"], "check": "true"}]})
                .to_string(),
        );
        self.put("src/a.txt", "two\n");
        p["tasks"][0]["id"].as_str().unwrap().to_string()
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn db(&self) -> Connection {
        let c = Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(10)).unwrap();
        c
    }
    fn schema(&self) -> String {
        self.db()
            .query_row("SELECT v FROM meta WHERE k='schema'", [], |r| r.get(0))
            .unwrap()
    }
    fn rec_fts_columns(&self) -> Vec<String> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT name FROM pragma_table_info('rec_fts')")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
    fn task_status(&self, id: &str) -> String {
        self.db()
            .query_row("SELECT status FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .unwrap()
    }
    /// What another `ktb` version does on open: rebuild the index for its
    /// own schema. Schema 4 (0.0.17 and before) had a one-column `rec_fts`.
    fn rebuilt_by(&self, schema: &str, rec_fts: &str) {
        self.db()
            .execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 DROP TABLE rec_fts;
                 CREATE VIRTUAL TABLE rec_fts USING fts5({rec_fts}, content='', contentless_delete=1, tokenize='unicode61');
                 DELETE FROM recs;
                 UPDATE meta SET v='{schema}' WHERE k='schema';
                 DELETE FROM meta WHERE k IN ('gen', 'synced');
                 COMMIT;"
            ))
            .unwrap();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A `ktb mcp` session kept open across calls, as a host keeps it.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
    id: u64,
}

impl Mcp {
    fn start(r: &Repo) -> Mcp {
        let mut child = r.cmd(&["mcp"]).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut m = Mcp {
            child,
            stdin,
            out,
            id: 0,
        };
        m.send("initialize", json!({}));
        m
    }
    fn send(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            assert!(self.out.read_line(&mut line).unwrap() > 0, "ktb mcp exited");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == self.id {
                return v;
            }
        }
    }
    /// Call a tool; its reply as JSON, or panic with the error it gave.
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let v = self.send("tools/call", json!({"name": tool, "arguments": args}));
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
        assert_ne!(v["result"]["isError"], true, "{tool}: {text}");
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{tool}: {e}: {text}"))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_index_error_after_the_commit_keeps_the_reply() {
    // int-jcpzfq#ac1: the commit landed, the sync after it failed. The
    // reply still says pass and the sha, with the error beside them.
    let r = Repo::new("cli");
    let id = r.task();
    let before = r.head();
    // The shape the reporter's cache had under this build's schema number.
    r.rebuilt_by(&r.schema(), "words");
    let o = r.run(&["verify", &id, "--commit", "--json"], "");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let v: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "no reply ({e}): {}{stdout}",
            String::from_utf8_lossy(&o.stderr)
        )
    });
    assert_eq!(o.status.code(), Some(0), "{v}");
    assert_eq!(v["pass"], true, "{v}");
    assert_ne!(r.head(), before, "committed");
    assert_eq!(v["sha"], r.head(), "{v}");
    assert!(
        v["index_error"].as_str().unwrap_or("").contains("rec_fts"),
        "{v}"
    );
    assert_eq!(r.task_status(&id), "done");
}

#[test]
fn an_index_error_after_the_commit_keeps_the_reply_over_mcp() {
    // int-jcpzfq#ac1: the same over MCP.
    let r = Repo::new("mcp");
    let id = r.task();
    r.rebuilt_by(&r.schema(), "words");
    let mut m = Mcp::start(&r);
    let v = m.call("verify", json!({"task": id, "commit": true}));
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["sha"], r.head(), "{v}");
    assert!(
        v["index_error"].as_str().unwrap_or("").contains("rec_fts"),
        "{v}"
    );
}

#[test]
fn a_state_error_after_the_commit_keeps_the_reply() {
    // int-jcpzfq#ac1: a run-state write after the commit fails (here the
    // outcome row); the reply names it beside the pass and the sha.
    let r = Repo::new("state");
    let id = r.task();
    r.db()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON outcomes
             BEGIN SELECT RAISE(ABORT, 'outcome refused'); END;",
        )
        .unwrap();
    let o = r.run(&["verify", &id, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("no reply ({e}): {}", String::from_utf8_lossy(&o.stderr)));
    assert_eq!(o.status.code(), Some(0), "{v}");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["sha"], r.head(), "{v}");
    assert_eq!(v["outcome"], 0, "{v}");
    let err = v["index_error"].as_str().unwrap_or("");
    assert!(
        err.starts_with("state: ") && err.contains("outcome refused"),
        "{v}"
    );
}

#[test]
fn an_open_cache_rebuilt_by_another_version_is_rebuilt_at_the_next_sync() {
    // int-jcpzfq#ac2: an MCP server holds the cache open while an older
    // ktb (schema 4) and then a newer one (schema 6, a column more)
    // rebuild the index for their own schema. Its next sync rebuilds it
    // for this build's schema, and run state stays.
    let r = Repo::new("open");
    let id = r.task();
    let status = r.task_status(&id);
    let ours = r.schema();
    let mut m = Mcp::start(&r);
    m.call("sync", json!({}));
    for (theirs, rec_fts) in [("4", "words"), ("6", "head, words, refs")] {
        r.rebuilt_by(theirs, rec_fts);
        let s = m.call("sync", json!({}));
        assert!(s["records"].as_u64().unwrap_or(0) > 0, "{theirs}: {s}");
        assert_eq!(r.schema(), ours, "after schema {theirs}");
        assert_eq!(
            r.rec_fts_columns(),
            ["head", "words"],
            "after schema {theirs}"
        );
        let found = m.call("recall", json!({"text": "change"}));
        assert!(found.get("records").is_some(), "{theirs}: {found}");
    }
    assert_eq!(r.task_status(&id), status, "run state kept");
}

#[test]
fn opening_a_cache_of_another_schema_rebuilds_its_index() {
    // int-jcpzfq#ac3: on open, older or newer, the index is rebuilt and
    // run state stays (as before this fix; a guard).
    let r = Repo::new("open-cli");
    let id = r.task();
    let status = r.task_status(&id);
    let ours = r.schema();
    for (theirs, rec_fts) in [("4", "words"), ("6", "head, words, refs")] {
        r.rebuilt_by(theirs, rec_fts);
        r.ok(&["sync", "--json"], "");
        assert_eq!(r.schema(), ours, "after schema {theirs}");
        assert_eq!(
            r.rec_fts_columns(),
            ["head", "words"],
            "after schema {theirs}"
        );
    }
    assert_eq!(r.task_status(&id), status, "run state kept");
}
