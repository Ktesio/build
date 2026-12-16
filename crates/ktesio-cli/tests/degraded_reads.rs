//! Commands that only read answer when the cache can't be written: from the
//! index as last synced, or from one in memory.

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_context::{PackArgs, pack_with};
use ktesio_index::{Models, sync_to_read};
use ktesio_model::{Config, Repo as Root};
use ktesio_store::Store;
use serde_json::{Value, json};

const READS: &[&[&str]] = &[
    &["recall", "--text", "gizmo"],
    &["pack", "gamma gizmo"],
    &["check", "--all"],
    &["digest"],
];

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// One source, one decision on it, synced or not.
    fn new(name: &str, synced: bool) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-degraded-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/src", "repo/.ktesio/decisions", "home", "tmp"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\n");
        r.put("src/gamma.rs", "pub fn gamma_gizmo() {}\n");
        r.put(
            ".ktesio/decisions/dec-aaaaaa.md",
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Keep the gizmo\"\ncreated = \"2026-01-01\"\npaths = [\"src/gamma.rs\"]\n+++\n\nKeep it.\n",
        );
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        if synced {
            r.ok(&["sync"]);
        }
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        std::fs::write(self.root().join(rel), text).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("TMPDIR", self.dir.join("tmp"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null());
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).arg("--json").output().unwrap()
    }
    /// The JSON reply of a command that must exit 0.
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Make the whole checkout read-only, as a read-only mount is; false for
    /// root, who writes anyway.
    fn freeze(&self) -> bool {
        chmod(&self.root(), "a-w");
        std::fs::write(self.root().join("probe"), "").is_err()
    }
    /// Every path in the checkout, in the user's home and in the temp folder.
    fn files(&self) -> Vec<String> {
        let o = Command::new("find")
            .args(["repo", "home", "tmp"])
            .current_dir(&self.dir)
            .output()
            .unwrap();
        let mut v: Vec<String> = String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        v.sort();
        v
    }
    /// The answers of one MCP server to these tool calls, in order.
    /// `between` runs after the first.
    fn mcp(&self, calls: &[(&str, Value)], between: impl FnOnce()) -> Vec<Value> {
        use std::io::{BufRead, BufReader};
        let mut child = self
            .cmd(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut ask = |id: usize, method: &str, params: Value| -> Value {
            let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            writeln!(input, "{msg}").unwrap();
            let line = lines.next().expect("an answer").unwrap();
            serde_json::from_str(&line).unwrap()
        };
        ask(
            0,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "t", "version": "1"}}),
        );
        let mut between = Some(between);
        let out = calls
            .iter()
            .enumerate()
            .map(|(i, (name, args))| {
                if i == 1 {
                    between.take().expect("once")();
                }
                ask(
                    i + 1,
                    "tools/call",
                    json!({"name": name, "arguments": args}),
                )["result"]
                    .clone()
            })
            .collect();
        drop(input);
        child.wait().unwrap();
        out
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        chmod(&self.root(), "u+w");
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn chmod(path: &Path, mode: &str) {
    // Not run: a checkout's folders and sources.
    let _ = Command::new("chmod").args(["-R", mode]).arg(path).status();
}

/// The text of a tool's answer, as JSON where it is.
fn said(v: &Value) -> Value {
    let t = v["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(t).unwrap_or_else(|_| t.into())
}

/// int-t3qgk5#ac6: in a read-only checkout, recall, pack, check and digest
/// answer from the index as last synced and say so; what must write fails,
/// naming the cause (int-t3qgk5#ac8).
#[test]
fn a_read_only_checkout_answers_as_last_synced() {
    let r = Repo::new("frozen", true);
    r.put("src/gamma.rs", "pub fn gamma_gadget() {}\n");
    if !r.freeze() {
        return;
    }
    for args in READS {
        let v = r.ok(args);
        let why = v["stale"]
            .as_str()
            .unwrap_or_else(|| panic!("{args:?}: {v}"));
        assert!(why.contains(".ktesio/cache can't be written"), "{why}");
        assert!(why.contains("read-only for this user"), "{why}");
        assert!(why.contains("as last synced at "), "{why}");
        assert_eq!(v["warning"], Value::Null, "{v}");
    }
    let v = r.ok(&["recall", "--text", "gizmo"]);
    assert_eq!(v["records"][0]["id"], "dec-aaaaaa", "{v}");
    let v = r.ok(&["pack", "gamma gizmo"]);
    assert!(v["pack"].to_string().contains("gamma_gizmo"), "{v}");
    assert!(r.ok(&["digest"])["text"].to_string().contains("stale: "));
    // A person sees it too.
    let o = r.cmd(&["recall", "--text", "gizmo"]).output().unwrap();
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("\"stale\""),
        "{o:?}"
    );
    for args in [&["sync"][..], &["share"], &["accept", "asm-aaaaaa"]] {
        let o = r.run(args);
        assert_eq!(o.status.code(), Some(3), "{args:?}: {o:?}");
        let e = String::from_utf8_lossy(&o.stderr);
        assert!(e.contains("read-only for this user"), "{args:?}: {e}");
        assert!(
            e.contains("B free); make the folder writable"),
            "{args:?}: {e}"
        );
    }
}

/// int-t3qgk5#ac7: with no cache and no way to make one, the index is built
/// in memory. It is current, so nothing calls it stale, and no file is left
/// anywhere.
#[test]
fn a_read_only_checkout_without_a_cache_indexes_in_memory() {
    let r = Repo::new("bare", false);
    if !r.freeze() {
        return;
    }
    let before = r.files();
    for args in READS {
        let v = r.ok(args);
        assert_eq!(v["stale"], Value::Null, "{v}");
        let w = v["warning"]
            .as_str()
            .unwrap_or_else(|| panic!("{args:?}: {v}"));
        assert!(w.contains("index built in memory"), "{w}");
        assert!(w.contains("can't be written"), "{w}");
    }
    let v = r.ok(&["recall", "--text", "gizmo"]);
    assert_eq!(v["records"][0]["id"], "dec-aaaaaa", "{v}");
    let v = r.ok(&["pack", "gamma gizmo"]);
    assert!(v["pack"].to_string().contains("gamma_gizmo"), "{v}");
    assert_eq!(r.files(), before);
}

/// int-t3qgk5#ac6, int-t3qgk5#ac7: a cache of an older schema can't be
/// rebuilt in place, one from another checkout isn't trusted and one the disk
/// had no room for is empty: each gives an index in memory. A newer ktb's is
/// refused as ever, and a damaged one named.
#[test]
fn a_cache_this_ktb_cannot_use_is_not_read() {
    for case in ["1", "99", "foreign", "empty", "damaged"] {
        let r = Repo::new(&format!("other{case}"), true);
        let db = r.root().join(".ktesio/cache/index.db");
        match case {
            "foreign" => {
                r.git(&["add", "-f", ".ktesio/cache/index.db"]);
                std::fs::remove_file(r.root().join(".ktesio/cache/index.db.vetted")).unwrap();
            }
            "empty" => std::fs::write(&db, "").unwrap(),
            "damaged" => std::fs::write(&db, "no database at all\n".repeat(99)).unwrap(),
            schema => {
                let c = ktesio_store::rusqlite::Connection::open(&db).unwrap();
                c.execute("UPDATE meta SET v=?1 WHERE k='schema'", [schema])
                    .unwrap();
            }
        }
        if !r.freeze() {
            return;
        }
        if let Some(why) = match case {
            "99" => Some("schema 99"),
            "damaged" => Some("is damaged"),
            _ => None,
        } {
            let o = r.run(READS[0]);
            assert_eq!(o.status.code(), Some(3), "{o:?}");
            assert!(String::from_utf8_lossy(&o.stderr).contains(why), "{o:?}");
            continue;
        }
        let v = r.ok(READS[0]);
        assert_eq!(v["records"][0]["id"], "dec-aaaaaa", "{v}");
        assert!(v["warning"].to_string().contains("in memory"), "{v}");
    }
}

/// int-t3qgk5#ac6: a full disk stops the sync, not the answer. Nothing is
/// half written, and with room again the next call is current.
#[test]
fn a_full_disk_answers_as_last_synced() {
    let r = Repo::new("full", true);
    let (repo, cfg) = (Root::new(r.root()), Config::load(&r.root()).unwrap());
    let mut s = Store::open_to_read(&r.root()).unwrap();
    let pages: i64 = s
        .conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    s.conn.pragma_update(None, "max_page_count", pages).unwrap();
    for i in 0..200 {
        r.put(
            &format!("src/f{i}.rs"),
            &format!("/// Words for item {i}.\npub fn new_thing_{i}() {{}}\n"),
        );
    }
    let mut models = Models::default();
    let ask = |task: &str| PackArgs {
        task: task.into(),
        ..Default::default()
    };
    let out = pack_with(&repo, &cfg, &mut s, ask("gamma gizmo"), &mut models).unwrap();
    assert!(out.pack.contains("gamma_gizmo"), "{}", out.pack);
    let why = out.stale.unwrap();
    assert!(why.contains("the disk is full"), "{why}");
    assert!(why.contains("free some space"), "{why}");
    // `ktb run` writes next: for it the full disk is an error.
    assert!(ktesio_context::pack(&repo, &cfg, &mut s, ask("gamma gizmo")).is_err());
    assert!(!s.in_memory());

    s.conn
        .pragma_update(None, "max_page_count", 1 << 20)
        .unwrap();
    let out = pack_with(&repo, &cfg, &mut s, ask("new thing 7"), &mut models).unwrap();
    assert!(
        out.stale.is_none() && out.pack.contains("new_thing_"),
        "{out:?}"
    );
}

/// int-t3qgk5#ac6: when a full disk stops sync_to_read inside `digest`
/// after `Store::open` succeeded, the digest watermark does not advance
/// even though updating the small `meta` row in place would fit.
#[test]
fn a_full_disk_does_not_advance_the_digest_mark() {
    let r = Repo::new("digestfull", true);
    let (repo, cfg) = (Root::new(r.root()), Config::load(&r.root()).unwrap());
    let mut s = Store::open_to_read(&r.root()).unwrap();
    assert!(s.unwritable.is_none());
    s.set_meta("digest_at", "1000000000").unwrap();
    let pages: i64 = s
        .conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    s.conn.pragma_update(None, "max_page_count", pages).unwrap();
    for i in 0..200 {
        r.put(
            &format!("src/f{i}.rs"),
            &format!("/// Words for item {i}.\npub fn new_thing_{i}() {{}}\n"),
        );
    }
    let out =
        ktesio_verify::digest(&repo, &cfg, &mut s, ktesio_verify::DigestArgs::default()).unwrap();
    assert!(out.stale.is_some(), "{out:?}");
    assert_eq!(
        s.meta("digest_at").unwrap().as_deref(),
        Some("1000000000"),
        "stale digest must not move digest_at"
    );
}

/// int-t3qgk5#ac7: a first sync the disk has no room for leaves an empty
/// index, and "no match" from it would be no answer.
#[test]
fn a_full_disk_before_the_first_sync_indexes_in_memory() {
    let r = Repo::new("fullfirst", false);
    let (repo, cfg) = (Root::new(r.root()), Config::load(&r.root()).unwrap());
    let mut s = Store::open_to_read(&r.root()).unwrap();
    s.conn.execute_batch("PRAGMA max_page_count=1").unwrap();
    for i in 0..200 {
        r.put(
            &format!("src/f{i}.rs"),
            &format!("pub fn new_thing_{i}() {{}}\n"),
        );
    }
    let said = sync_to_read(&repo, &cfg, &mut s, &mut Models::default()).unwrap();
    assert!(s.in_memory() && said.stale.is_none());
    let w = said.warning.unwrap();
    assert!(
        w.contains("the disk is full") && w.contains("in memory"),
        "{w}"
    );
    assert_eq!(s.counts().unwrap().0, 201);
    // The real cache's marker is not this index's to write.
    assert!(!r.root().join(".ktesio/cache/synced").exists());
}

/// int-t3qgk5#ac6: one MCP server answers through a checkout that turns
/// read-only and back. Run state never goes to the index in memory.
#[test]
fn a_server_goes_back_to_the_cache() {
    let plan = json!({"tasks": [{"goal": "Change gamma", "files": ["src/gamma.rs"]}]});
    let recall = json!({"text": "gizmo"});
    for synced in [true, false] {
        let r = Repo::new(&format!("server{synced}"), synced);
        if !r.freeze() {
            return;
        }
        let a = r.mcp(
            &[
                ("recall", recall.clone()),
                ("recall", recall.clone()),
                ("plan", plan.clone()),
                ("status", json!({})),
            ],
            || chmod(&r.root(), "u+w"),
        );
        let field = if synced { "stale" } else { "warning" };
        assert!(said(&a[0])[field].is_string(), "{}", a[0]);
        assert_eq!(said(&a[0])["records"][0]["id"], "dec-aaaaaa");
        assert_eq!(said(&a[1])[field], Value::Null, "{}", a[1]);
        let slice = said(&a[2])["slice"].as_str().unwrap().to_string();
        assert!(said(&a[3])["next"].to_string().contains(&slice), "{}", a[3]);
        // In the cache, where another ktb sees it.
        assert!(r.ok(&["status"])["next"].to_string().contains(&slice));
    }
    // A write while it is read-only says why, and keeps nothing.
    let r = Repo::new("serverwrite", false);
    if r.freeze() {
        let a = r.mcp(&[("recall", recall), ("plan", plan)], || {});
        assert_eq!(a[1]["isError"], true, "{}", a[1]);
        assert!(
            said(&a[1]).to_string().contains("can't be written"),
            "{}",
            a[1]
        );
    }
}
