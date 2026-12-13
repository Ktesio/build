//! End-to-end: status moves from `sync` (commits ktb didn't make) and
//! `record --state` (`deps-done`). With no `on` anywhere, nothing is
//! written.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

/// heronis.run's statuses with the design's moves, plus `spec` and
/// `blocked` for the events heronis does not use.
const MOVES: &str = r#"
[[status]]
name = "backlog"
on = { deps-done = "ready-for-dev" }
[[status]]
name = "ready-for-dev"
on = { planned = "in-progress", committed = "in-progress" }
[[status]]
name = "spec"
on = { checks-cited = "review", slice-closed = "review" }
[[status]]
name = "in-progress"
active = true
on = { built = "review", task-stopped = "blocked" }
[[status]]
name = "blocked"
next = false
[[status]]
name = "review"
next = false
[[status]]
name = "merged"
done = true
[[status]]
name = "done"
done = true
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, `ktesio.toml` holding `statuses`.
    fn new(name: &str, statuses: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-moves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No model is fetched; verify runs only the task's check.
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{statuses}"),
        );
        r.put("src/a.txt", "one\n");
        r.commit("start");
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
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// An intent written by hand, as a person or an import would.
    fn intent(&self, id: &str, created: &str, status: &str, extra: &str) {
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"Work {id}\"\ncreated = \"{created}\"\ntags = [\"status-{status}\"]\n{extra}+++\n\nWhy.\nac1: it works\n"
            ),
        );
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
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
    /// The live intent `id` stands for, read from the files (the index may
    /// lag a record written by a move): its tags and body.
    fn live(&self, id: &str) -> Value {
        let dir = self.root().join(".ktesio/intents");
        let files: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        let field = |f: &str, key: &str| -> String {
            f.lines()
                .find_map(|l| l.strip_prefix(&format!("{key} = ")))
                .unwrap_or_default()
                .to_string()
        };
        let mut at = id.to_string();
        while let Some(f) = files
            .iter()
            .find(|f| field(f, "supersedes").contains(&format!("\"{at}\"")))
        {
            at = field(f, "id").trim_matches('"').to_string();
        }
        let f = files
            .iter()
            .find(|f| field(f, "id").trim_matches('"') == at)
            .unwrap();
        let body = f.splitn(3, "+++").nth(2).unwrap_or_default().to_string();
        serde_json::json!({"id": at, "tags": field(f, "tags"), "body": body})
    }
    fn status_of(&self, id: &str) -> String {
        let r = self.live(id);
        let tags = r["tags"].as_str().unwrap();
        let at = tags.find("status-").unwrap() + "status-".len();
        tags[at..].split('"').next().unwrap().to_string()
    }
    fn dirty(&self) -> bool {
        !self
            .git(&["status", "--porcelain", ".ktesio/intents"])
            .trim()
            .is_empty()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn tags_of(v: &Value) -> String {
    v["tags"].to_string()
}

/// With no `on` anywhere, `sync` reads and writes nothing for moves and no
/// marker is kept.
#[test]
fn no_moves_configured_writes_nothing() {
    let r = Repo::new("default", "");
    r.intent("int-a00001", "2026-12-01", "open", "");
    r.commit("records");
    r.put("tests/a.rs", "// int-a00001#ac1\n");
    r.commit("cite");
    for _ in 0..2 {
        let s = r.ok(&["sync", "--json"], "");
        assert!(s.get("moved").is_none(), "{s}");
    }
    assert!(!r.root().join(".ktesio/cache/moved").exists());
    assert!(!r.dirty());
    assert_eq!(r.status_of("int-a00001"), "open");
}

/// int-qn0s8w#ac6: an intent a person moved back after its checks were
/// cited stays through later `sync` runs, and the person's state drops the
/// ktb mark.
#[test]
fn a_hand_move_back_stays() {
    let r = Repo::new("hand-back", MOVES);
    r.intent("int-c00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    r.put("tests/c.rs", "// int-c00001#ac1\n");
    r.commit("cite by hand");
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"][0]["to"], "review", "{s}");
    assert!(tags_of(&r.live("int-c00001")).contains("moved-by-ktb"));
    let back = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-c00001",
            "--state",
            "in-progress",
            "--json",
        ],
        "",
    );
    assert_eq!(back["resolved_from"], "int-c00001", "{back}");
    assert!(back.get("deps_moved").is_none(), "{back}");
    let live = r.live("int-c00001");
    assert!(!tags_of(&live).contains("moved-by-ktb"), "{live}");
    assert!(!live["body"].as_str().unwrap().contains("Moved:"), "{live}");
    r.commit("back to work");
    for _ in 0..2 {
        let s = r.ok(&["sync", "--json"], "");
        assert!(s.get("moved").is_none(), "{s}");
    }
    assert_eq!(r.status_of("int-c00001"), "in-progress");
}

/// int-qn0s8w#ac7: `sync` after hand commits writes the moves their events
/// cause, naming the commit; the second `sync` writes nothing.
#[test]
fn sync_moves_for_hand_commits() {
    let r = Repo::new("sync", MOVES);
    r.intent("int-d00001", "2026-12-01", "in-progress", "");
    r.intent("int-d00002", "2026-12-02", "ready-for-dev", "");
    r.commit("records");
    // A first sync marks where moves start.
    let s = r.ok(&["sync", "--json"], "");
    assert!(s.get("moved").is_none(), "{s}");
    assert!(r.root().join(".ktesio/cache/moved").exists());
    r.put("tests/d.rs", "// int-d00001#ac1\n");
    r.commit("cites the last check");
    r.put("src/b.txt", "two\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "wip\n\nKtesio-Intent: int-d00002"]);
    let head = r
        .git(&["rev-parse", "--short=7", "HEAD"])
        .trim()
        .to_string();
    let s = r.ok(&["sync", "--json"], "");
    let moved = s["moved"].as_array().unwrap();
    let find = |id: &str| moved.iter().find(|m| m["from_id"] == id).unwrap();
    assert_eq!(find("int-d00001")["to"], "review", "{s}");
    assert_eq!(find("int-d00001")["event"], "built", "{s}");
    assert_eq!(find("int-d00002")["to"], "in-progress", "{s}");
    assert_eq!(find("int-d00002")["event"], "committed", "{s}");
    assert_eq!(moved.len(), 2, "{s}");
    let live = r.live("int-d00001");
    let body = live["body"].as_str().unwrap();
    assert!(
        body.contains(&format!("Moved: in-progress -> review on built ({head})")),
        "{body}"
    );
    assert!(tags_of(&live).contains("moved-by-ktb"), "{live}");
    // Written, not committed.
    assert!(r.dirty());
    let s = r.ok(&["sync", "--json"], "");
    assert!(s.get("moved").is_none(), "{s}");
    let again = r.git(&["status", "--porcelain", ".ktesio/intents"]);
    let s = r.ok(&["sync", "--json"], "");
    assert!(s.get("moved").is_none(), "{s}");
    assert_eq!(again, r.git(&["status", "--porcelain", ".ktesio/intents"]));
}

/// int-c0kkth#ac3: when the moves mark cannot be saved, `sync` still
/// writes its moves, keeps the old sha and says so in `warning`; once the
/// mark can be saved, the window read again moves nothing twice.
#[cfg(unix)]
#[test]
fn sync_warns_when_its_mark_cannot_be_saved() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("mark-ro", MOVES);
    r.intent("int-f00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    let mark = r.root().join(".ktesio/cache/moved");
    let old = std::fs::read_to_string(&mark).unwrap();
    std::fs::set_permissions(&mark, std::fs::Permissions::from_mode(0o444)).unwrap();
    // A process that can write anyway (root) cannot show this.
    if std::fs::OpenOptions::new().write(true).open(&mark).is_ok() {
        return;
    }
    r.put("tests/f.rs", "// int-f00001#ac1\n");
    r.commit("cites the last check");
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"][0]["to"], "review", "{s}");
    let w = s["warning"].as_str().unwrap_or_default();
    assert!(w.contains(".ktesio/cache/moved"), "{s}");
    assert_eq!(std::fs::read_to_string(&mark).unwrap(), old);
    // Read again while the mark is stuck: warned, and nothing moves twice.
    let s = r.ok(&["sync", "--json"], "");
    assert!(
        s.get("moved").is_none() && s.get("warning").is_some(),
        "{s}"
    );
    std::fs::set_permissions(&mark, std::fs::Permissions::from_mode(0o644)).unwrap();
    let s = r.ok(&["sync", "--json"], "");
    assert!(
        s.get("moved").is_none() && s.get("warning").is_none(),
        "{s}"
    );
    let head = r.git(&["rev-parse", "HEAD"]);
    let now = std::fs::read_to_string(&mark).unwrap();
    assert_eq!(now.lines().next(), Some(head.trim()));
    assert_eq!(r.status_of("int-f00001"), "review");
    // The move written while the mark was stuck is listed now: discarded,
    // the next sync writes it again.
    r.git(&["checkout", "--", ".ktesio/intents"]);
    r.git(&["clean", "-fdq", "--", ".ktesio/intents"]);
    assert_eq!(r.status_of("int-f00001"), "in-progress");
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"][0]["to"], "review", "{s}");
    assert_eq!(r.status_of("int-f00001"), "review");
}

/// `record --state` on the last dependency moves a backlog dependent
/// (`deps-done`) and lists it in `deps_moved`.
#[test]
fn state_fires_deps_done_on_dependents() {
    let r = Repo::new("deps", MOVES);
    r.intent("int-e00001", "2026-12-01", "in-progress", "");
    r.intent(
        "int-e00002",
        "2026-12-02",
        "backlog",
        "links = [\"depends_on:int-e00001\"]\n",
    );
    r.commit("records");
    let v = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-e00001",
            "--state",
            "merged",
            "--json",
        ],
        "",
    );
    assert!(v.get("moved").is_none(), "no cut title: {v}");
    let m = &v["deps_moved"][0];
    assert_eq!(m["from_id"], "int-e00002", "{v}");
    assert_eq!(
        (m["to"].as_str(), m["event"].as_str()),
        (Some("ready-for-dev"), Some("deps-done")),
        "{v}"
    );
    assert_eq!(r.status_of("int-e00002"), "ready-for-dev");
    assert!(tags_of(&r.live("int-e00002")).contains("moved-by-ktb"));
    // A second sync, after the person commits, does not move it again.
    r.commit("moves");
    r.ok(&["sync", "--json"], "");
    assert!(!r.dirty());
    assert_eq!(r.status_of("int-e00002"), "ready-for-dev");
}

/// Records that supersede `id`, read from the files.
fn superseding(r: &Repo, id: &str) -> usize {
    std::fs::read_dir(r.root().join(".ktesio/intents"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .filter(|f| {
            f.lines()
                .any(|l| l.starts_with("supersedes = ") && l.contains(&format!("\"{id}\"")))
        })
        .count()
}

/// int-qn0s8w#ac7: two `sync`s at once (two terminals, a hook and a
/// person) write one move between them, never two records that both
/// supersede the intent.
#[test]
fn concurrent_syncs_write_one_move() {
    let r = Repo::new("race", MOVES);
    r.intent("int-f00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    r.put("tests/f.rs", "// int-f00001#ac1\n");
    r.commit("cite by hand");
    let bin = env!("CARGO_BIN_EXE_ktb");
    let kids: Vec<_> = (0..4)
        .map(|_| {
            Command::new(bin)
                .args(["sync", "--json"])
                .current_dir(r.root())
                .env("HOME", r.dir.join("home"))
                // Init's model fetch fails at once, so the test stays offline.
                .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
                .env("KTESIO_APPS_DIR", &r.dir)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut moved = 0;
    for k in kids {
        let o = k.wait_with_output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        moved += v["moved"].as_array().map_or(0, Vec::len);
    }
    assert_eq!(moved, 1);
    assert_eq!(superseding(&r, "int-f00001"), 1);
    assert_eq!(r.status_of("int-f00001"), "review");
    // The lock file stays; its OS lock was let go.
    let lock = r.root().join(".ktesio/cache/moves.lock");
    assert!(
        ktesio_model::lock_file(&lock, std::time::Duration::from_secs(2))
            .unwrap()
            .is_some()
    );
}

/// int-ax39nt#ac2: `record --state` reads and restates under the moves
/// lock. A writer that holds the lock and writes a move of the intent
/// meanwhile is waited for, then followed: the intent keeps one live
/// successor, where reading before the lock wrote a second one.
#[test]
fn a_restate_waits_for_a_move_under_the_lock() {
    let r = Repo::new("restate-lock", MOVES);
    r.intent("int-h00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    let lock = ktesio_model::lock_file(
        &r.root().join(".ktesio/cache/moves.lock"),
        std::time::Duration::from_secs(2),
    )
    .unwrap()
    .expect("the moves lock");
    let bin = env!("CARGO_BIN_EXE_ktb");
    let kid = Command::new(bin)
        .args([
            "record",
            "intent",
            "--supersedes",
            "int-h00001",
            "--state",
            "done",
            "--json",
        ])
        .current_dir(r.root())
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", r.dir.join("home"))
        // Init's model fetch fails at once, so the test stays offline.
        .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
        .env("KTESIO_APPS_DIR", &r.dir)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert_eq!(
        superseding(&r, "int-h00001"),
        0,
        "restated while the lock was held"
    );
    // The lock holder writes its move, then lets go.
    r.intent(
        "int-h00002",
        "2026-12-02",
        "review",
        "supersedes = [\"int-h00001\"]\n",
    );
    drop(lock);
    let o = kid.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(out["resolved_from"], "int-h00001");
    assert_eq!(superseding(&r, "int-h00001"), 1);
    assert_eq!(superseding(&r, "int-h00002"), 1);
    assert_eq!(r.status_of("int-h00001"), "done");
}

/// int-qn0s8w#ac7: an intent whose record has an uncommitted edit that
/// keeps its status still moves for the window's event; one whose status
/// a person changed after HEAD does not (the event came first).
#[test]
fn an_uncommitted_edit_keeps_the_event() {
    let r = Repo::new("edited", MOVES);
    r.intent("int-g00001", "2026-12-01", "in-progress", "");
    r.intent("int-g00002", "2026-12-01", "review", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    // An edit of the text, not committed.
    let p = r.root().join(".ktesio/intents/int-g00001.md");
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replace("Why.", "Why, said better.")).unwrap();
    // A hand move of g00002 into in-progress, not committed.
    let p2 = r.root().join(".ktesio/intents/int-g00002.md");
    let text = std::fs::read_to_string(&p2).unwrap();
    std::fs::write(&p2, text.replace("status-review", "status-in-progress")).unwrap();
    r.put("tests/g.rs", "// int-g00001#ac1\n// int-g00002#ac1\n");
    r.git(&["add", "tests"]);
    r.git(&["commit", "-qm", "cite by hand"]);
    let s = r.ok(&["sync", "--json"], "");
    let moved = s["moved"].as_array().unwrap();
    assert_eq!(moved.len(), 1, "{s}");
    assert_eq!(moved[0]["from_id"], "int-g00001", "{s}");
    assert_eq!(moved[0]["to"], "review", "{s}");
    assert_eq!(r.status_of("int-g00002"), "in-progress");
}

/// int-qn0s8w#ac7: a move `sync` wrote that a person discarded before
/// committing it is written again by the next `sync`, for the same event
/// and commit.
#[test]
fn a_discarded_move_is_written_again() {
    let r = Repo::new("discard", MOVES);
    r.intent("int-h00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    r.put("tests/h.rs", "// int-h00001#ac1\n");
    r.commit("cite by hand");
    let head = r
        .git(&["rev-parse", "--short=7", "HEAD"])
        .trim()
        .to_string();
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"][0]["commit"], head.as_str(), "{s}");
    let first = s["moved"][0]["id"].as_str().unwrap().to_string();
    r.git(&["clean", "-fdq", ".ktesio/intents"]);
    assert_eq!(r.status_of("int-h00001"), "in-progress");
    // Same HEAD: the move comes back.
    let s = r.ok(&["sync", "--json"], "");
    let m = &s["moved"][0];
    assert_eq!(
        (m["from_id"].as_str(), m["to"].as_str(), m["event"].as_str()),
        (Some("int-h00001"), Some("review"), Some("built")),
        "{s}"
    );
    assert_ne!(m["id"], first.as_str());
    assert!(
        r.live("int-h00001")["body"]
            .as_str()
            .unwrap()
            .contains(&format!("on built ({head})"))
    );
    // Discarded again, then a new commit: it comes back once.
    r.git(&["clean", "-fdq", ".ktesio/intents"]);
    r.put("src/c.txt", "three\n");
    r.commit("more");
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"].as_array().map_or(0, Vec::len), 1, "{s}");
    assert_eq!(superseding(&r, "int-h00001"), 1);
    // Committed: settled, nothing more.
    r.commit("moves");
    let s = r.ok(&["sync", "--json"], "");
    assert!(s.get("moved").is_none(), "{s}");
}

/// int-qn0s8w#ac7: a move `sync` wrote and the person committed after
/// later commits entered its status at that `sync`, so an event between
/// the two still moves it.
#[test]
fn a_committed_sync_move_keeps_its_window() {
    let r = Repo::new("late-commit", MOVES);
    r.intent("int-k00001", "2026-12-01", "ready-for-dev", "");
    r.commit("records");
    r.ok(&["sync", "--json"], "");
    r.put("src/k.txt", "k\n");
    r.git(&["add", "src"]);
    r.git(&["commit", "-qm", "start\n\nKtesio-Intent: int-k00001"]);
    let s = r.ok(&["sync", "--json"], "");
    assert_eq!(s["moved"][0]["to"], "in-progress", "{s}");
    r.put("tests/k.rs", "// int-k00001#ac1\n");
    r.git(&["add", "tests"]);
    r.git(&["commit", "-qm", "cite by hand"]);
    r.commit("the move");
    let s = r.ok(&["sync", "--json"], "");
    let m = &s["moved"][0];
    assert_eq!(
        (m["to"].as_str(), m["event"].as_str()),
        (Some("review"), Some("built")),
        "{s}"
    );
}

/// A mark that is not a commit id is never handed to git: it reads as a
/// first run.
#[test]
fn a_bad_mark_reads_as_a_first_run() {
    let r = Repo::new("bad-mark", MOVES);
    r.intent("int-j00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.put(".ktesio/cache/moved", "--output=/dev/null\n");
    let s = r.ok(&["sync", "--json"], "");
    assert!(s.get("moved").is_none(), "{s}");
    let head = r.git(&["rev-parse", "HEAD"]);
    let mark = std::fs::read_to_string(r.root().join(".ktesio/cache/moved")).unwrap();
    assert_eq!(mark.lines().next(), head.lines().next());
}
