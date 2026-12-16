//! Issue #187: two `ktb` versions on one checkout. One had the cache open
//! (a verify running its check, an MCP server) while the other rebuilt the
//! index for its own schema. The first then failed writing to tables of the
//! other shape, and in verify that error replaced the reply after the
//! commit had landed. An older index is rebuilt; a newer one is left alone
//! and named (int-755psf).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

const OURS: &str = env!("CARGO_PKG_VERSION");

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
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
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
    fn ktb(&self) -> Option<String> {
        self.db()
            .query_row("SELECT v FROM meta WHERE k='ktb'", [], |r| r.get(0))
            .ok()
    }
    fn set_ktb(&self, v: &str) {
        self.db()
            .execute("INSERT OR REPLACE INTO meta(k, v) VALUES('ktb', ?1)", [v])
            .unwrap();
    }
    fn decisions(&self) -> usize {
        std::fs::read_dir(self.root().join(".ktesio/decisions"))
            .unwrap()
            .count()
    }
    /// Give the cache the index of a ktb from the future.
    fn newer(&self) {
        self.rebuilt_by("99", "head, words, refs");
        self.set_ktb("99.0.0");
    }
    /// An intent a commit moves, and that commit made by hand: the next
    /// sync has a move to write. Returns what a refused one leaves as is.
    fn move_due(&self) -> (String, usize) {
        let cfg = std::fs::read_to_string(self.root().join("ktesio.toml")).unwrap();
        self.put(
            "ktesio.toml",
            &format!("{cfg}\n[[status]]\nname = \"todo\"\non = {{ committed = \"doing\" }}\n\n[[status]]\nname = \"doing\"\nactive = true\n"),
        );
        self.put(
            ".ktesio/intents/int-abc234.md",
            "+++\nid = \"int-abc234\"\nkind = \"intent\"\ntitle = \"Widgets save\"\ncreated = \"2026-12-01\"\ntags = [\"status-todo\"]\n+++\n\nac1: x\n",
        );
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "an intent"]);
        self.ok(&["sync", "--json"], "");
        self.git(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "by hand\n\nKtesio-Intent: int-abc234",
        ]);
        self.moves()
    }
    /// The moves mark, and how many intent records there are.
    fn moves(&self) -> (String, usize) {
        let mark = std::fs::read_to_string(self.root().join(".ktesio/cache/moved")).unwrap();
        let dir = std::fs::read_dir(self.root().join(".ktesio/intents")).unwrap();
        (mark, dir.count())
    }
    /// The index is still the one [`Repo::newer`] made.
    fn is_newer(&self, after: &str) {
        assert_eq!(self.schema(), "99", "after {after}");
        assert_eq!(
            self.rec_fts_columns(),
            ["head", "words", "refs"],
            "after {after}"
        );
        assert_eq!(self.ktb().as_deref(), Some("99.0.0"), "after {after}");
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
    // int-x1zf0g#ac1: the commit landed, the sync after it failed. The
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
    // int-x1zf0g#ac1: the same over MCP.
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
    // int-x1zf0g#ac1: a run-state write after the commit fails (here the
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
fn an_open_cache_an_older_version_rebuilt_is_rebuilt_at_the_next_sync() {
    // int-x1zf0g#ac2: an MCP server holds the cache open
    // while an older ktb (schema 4) rebuilds the index for its own schema.
    // Its next sync rebuilds it for this build's, and run state stays.
    let r = Repo::new("open");
    let id = r.task();
    let status = r.task_status(&id);
    let ours = r.schema();
    let mut m = Mcp::start(&r);
    m.call("sync", json!({}));
    r.rebuilt_by("4", "words");
    let s = m.call("sync", json!({}));
    assert!(s["records"].as_u64().unwrap_or(0) > 0, "{s}");
    assert_eq!(r.schema(), ours);
    assert_eq!(r.rec_fts_columns(), ["head", "words"]);
    let found = m.call("recall", json!({"text": "change"}));
    assert!(found.get("records").is_some(), "{found}");
    assert_eq!(r.task_status(&id), status, "run state kept");
}

#[test]
fn opening_a_cache_of_an_older_schema_rebuilds_its_index() {
    // int-x1zf0g#ac3 and int-755psf#ac7: on open, an
    // older index is rebuilt, run state stays and the cache names this ktb.
    let r = Repo::new("open-cli");
    let id = r.task();
    let status = r.task_status(&id);
    let ours = r.schema();
    r.rebuilt_by("4", "words");
    r.set_ktb("0.0.17");
    r.ok(&["sync", "--json"], "");
    assert_eq!(r.schema(), ours);
    assert_eq!(r.rec_fts_columns(), ["head", "words"]);
    assert_eq!(r.task_status(&id), status, "run state kept");
    assert_eq!(r.ktb().as_deref(), Some(OURS));
}

/// int-755psf#ac7: a newer ktb's index is left as it is. What needs the
/// index fails naming both versions and the ways out, and writes nothing
/// first; status, recall by id, doctor and run state still work.
#[test]
fn a_newer_index_is_kept_and_named() {
    let r = Repo::new("newer");
    r.put("src/b.rs", "pub fn beta() {}\n");
    r.put(
        ".specify/memory/constitution.md",
        "# C\n\n## Core Principles\n\n### I. Test first\n\nAlways.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "more"]);
    let id = r.task();
    r.newer();
    let decisions = r.decisions();
    for (args, stdin) in [
        (&["sync"][..], ""),
        (&["pack", "change a"], ""),
        (&["recall", "--text", "widget"], ""),
        (&["check"], ""),
        (&["digest", "--peek"], ""),
        (
            &["plan"],
            r#"{"tasks":[{"goal":"change b","files":["src/b.rs"]}]}"#,
        ),
        (&["import", "--from", "speckit"], ""),
    ] {
        let o = r.run(args, stdin);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(3), "{args:?}: {err}");
        for s in [
            "ktb 99.0.0 made .ktesio/cache/index.db (schema 99)",
            &format!("this is ktb {OURS} (schema "),
            "Run `ktb update`",
            "`ktb sync --full`",
        ] {
            assert!(err.contains(s), "{args:?}: {s}: {err}");
        }
        r.is_newer(&format!("{args:?}"));
    }
    assert_eq!(r.decisions(), decisions, "import wrote nothing");

    let st = r.ok(&["status", "--json"], "");
    let slice: String = r
        .db()
        .query_row("SELECT slice FROM tasks WHERE id=?1", [&id], |q| q.get(0))
        .unwrap();
    assert!(
        st["next"].to_string().contains(&slice),
        "its open slice: {st}"
    );
    let rec = r.ok(&["recall", "dec-abc234", "--json"], "");
    assert_eq!(rec["records"][0]["id"], "dec-abc234", "{rec}");
    let o = r.run(&["doctor", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    // What fails every command that reads the index fails doctor.
    assert_eq!((o.status.code(), &v["ok"]), (Some(3), &json!(false)));
    let row = v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "index")
        .unwrap();
    let says = |k: &str| row[k].as_str().unwrap_or("").to_string();
    assert_eq!(row["state"], "no", "{row}");
    assert!(says("how").starts_with("ktb 99.0.0 made"), "{row}");
    assert!(says("fallback").contains("`ktb sync --full`"), "{row}");
    r.is_newer("doctor");

    // Verify needs run state only: the commit lands, and the sync after it
    // says why the index did not follow.
    let v = r.ok(&["verify", &id, "--commit", "--json"], "");
    assert_eq!((&v["pass"], &v["sha"]), (&json!(true), &json!(r.head())));
    assert!(
        v["index_error"]
            .as_str()
            .unwrap_or("")
            .contains("ktb 99.0.0"),
        "{v}"
    );
    assert_eq!(r.task_status(&id), "done");
    // For a person: no way out is named that gets the same refusal.
    r.put("src/a.txt", "three\n");
    let o = r.run(&["verify", "change a", "--commit", "--tracked"], "");
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(
        said.contains("ktb sync --full") && !said.contains("retries the index"),
        "{said}"
    );

    // Closing a slice syncs too: refused before its revert commit is made.
    r.git(&["checkout", "-q", "--", "."]);
    let head = r.head();
    let o = r.run(&["plan", "--close", &slice, "--revert", &head], "");
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(r.head(), head, "nothing was reverted");
    r.is_newer("close");
}

/// int-755psf#ac7: a refused sync writes no status move first, on the
/// command line and over MCP; the sync that takes the index back does.
#[test]
fn a_refused_sync_moves_no_intent() {
    let r = Repo::new("newer-moves");
    let before = r.move_due();
    let mut m = Mcp::start(&r);
    r.newer();
    // Not named, or the server would refuse before its sync starts.
    r.db()
        .execute("DELETE FROM meta WHERE k='ktb'", [])
        .unwrap();
    let o = r.run(&["sync"], "");
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    assert_eq!(r.moves(), before, "the command line");
    let v = m.send("tools/call", json!({"name": "sync", "arguments": {}}));
    let text = v["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("a newer ktb made"), "{text}");
    assert_eq!(r.moves(), before, "over MCP");
    let s = r.ok(&["sync", "--full", "--json"], "");
    assert_eq!(s["moved"][0]["from_id"], "int-abc234", "{s}");
    assert_ne!(r.moves(), before);
}

/// int-755psf#ac7: a server that had the cache open, and an index whose
/// maker is not named.
#[test]
fn a_newer_index_is_kept_by_a_server_that_had_it_open() {
    let r = Repo::new("newer-mcp");
    r.task();
    let mut m = Mcp::start(&r);
    m.call("sync", json!({}));
    r.newer();
    r.db()
        .execute("DELETE FROM meta WHERE k='ktb'", [])
        .unwrap();
    for (tool, args) in [
        ("sync", json!({})),
        ("pack", json!({"task": "change a"})),
        ("recall", json!({"text": "widget"})),
    ] {
        let v = m.send("tools/call", json!({"name": tool, "arguments": args}));
        assert_eq!(v["result"]["isError"], true, "{v}");
        let text = v["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("a newer ktb made") && text.contains(&format!("this is ktb {OURS} ")),
            "{tool}: {text}"
        );
        assert_eq!(r.schema(), "99", "{tool}");
    }
    m.call("status", json!({}));
    m.call("recall", json!({"ids": ["dec-abc234"]}));
}

/// int-755psf#ac9, int-t08761#ac9: a git that can't list the files can't
/// fill the index again, so `sync --full` leaves the newer one as it is.
#[test]
fn a_full_sync_git_refuses_keeps_a_newer_index() {
    let r = Repo::new("back-refused");
    r.newer();
    let o = r
        .cmd(&["sync", "--full", "--json"])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(err.contains("safe.directory"), "{err}");
    r.is_newer("a refused full sync");
}

/// int-755psf#ac9: the deliberate way back to an older ktb.
#[test]
fn a_full_sync_takes_a_newer_index_back_and_keeps_run_state() {
    let r = Repo::new("back");
    let id = r.task();
    let ours = r.schema();
    r.newer();
    r.db()
        .execute_batch(
            "INSERT INTO spend(run, at, what, tokens) VALUES('run-1', 1, 'tsk', 7);
             INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms,
               retries, slice, sha, planning) VALUES(1, 't', 'fix', 'fast', 1, 1, 5, 0, 1, 0, '', '', 0);",
        )
        .unwrap();
    let state = |r: &Repo| -> Vec<i64> {
        ["slices", "tasks", "outcomes", "spend"]
            .iter()
            .map(|t| {
                r.db()
                    .query_row(&format!("SELECT count(*) FROM {t}"), [], |q| q.get(0))
                    .unwrap()
            })
            .collect()
    };
    let before = state(&r);
    assert_eq!(before, [1, 1, 1, 1]);
    let s = r.ok(&["sync", "--full", "--json"], "");
    assert!(s["records"].as_u64().unwrap_or(0) > 0, "{s}");
    assert_eq!(r.schema(), ours);
    assert_eq!(r.rec_fts_columns(), ["head", "words"]);
    assert_eq!(r.ktb().as_deref(), Some(OURS));
    assert_eq!(state(&r), before);
    assert_eq!(r.task_status(&id), "planned");

    // A newer ktb that kept the schema: nothing to rebuild, and this ktb
    // still names itself, so its server writes again.
    r.set_ktb("99.0.0");
    let mut m = Mcp::start(&r);
    let v = m.send("tools/call", json!({"name": "sync", "arguments": {}}));
    assert_eq!(v["result"]["isError"], true, "{v}");
    r.ok(&["sync", "--full", "--json"], "");
    assert_eq!(r.ktb().as_deref(), Some(OURS));
    m.call("sync", json!({}));
}

/// int-755psf#ac8: the stamp moves forward, with a write that happens
/// anyway: a sync with nothing to do writes nothing.
#[test]
fn the_stamp_moves_forward_and_only_with_a_write() {
    let r = Repo::new("stamp");
    assert_eq!(r.ktb().as_deref(), Some(OURS), "a new cache");
    r.ok(&["sync", "--json"], "");
    let db = r.db();
    let writes = || -> i64 {
        db.query_row("PRAGMA data_version", [], |q| q.get(0))
            .unwrap()
    };
    for (i, (was, then)) in [
        (Some("0.0.1"), OURS),
        (Some("junk"), OURS),
        (None, OURS),
        (Some(OURS), OURS),
        (Some("99.0.0"), "99.0.0"),
    ]
    .into_iter()
    .enumerate()
    {
        match was {
            Some(v) => r.set_ktb(v),
            None => {
                r.db()
                    .execute("DELETE FROM meta WHERE k='ktb'", [])
                    .unwrap();
            }
        }
        let v = writes();
        r.ok(&["sync", "--json"], "");
        assert_eq!(r.ktb().as_deref(), was, "nothing to do");
        assert_eq!(writes(), v, "{was:?}: a sync with nothing to do wrote");
        r.put("src/b.rs", &format!("pub fn beta_{i}() {{}}\n"));
        r.ok(&["sync", "--json"], "");
        assert_eq!(r.ktb().as_deref(), Some(then), "from {was:?}");
        assert_ne!(writes(), v);
    }
}
