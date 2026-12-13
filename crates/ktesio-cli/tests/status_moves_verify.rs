//! End-to-end: `[[status]]` moves in `plan` and `verify`. A status's `on`
//! table moves an intent out of it when `plan` opens or closes a slice, when
//! `verify --commit` makes the commit that causes the event (the record goes
//! into that commit), or when a task stops. With no moves, nothing is written.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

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
    /// The live intent `id` stands for, read from its record files:
    /// `tags` and `body`.
    fn live(&self, id: &str) -> Value {
        let dir = self.root().join(".ktesio/intents");
        let files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        let mut at = id.to_string();
        while let Some(next) = files.iter().find(|f| {
            f.lines()
                .any(|l| l.starts_with("supersedes = ") && l.contains(&format!("\"{at}\"")))
        }) {
            at = next
                .lines()
                .find_map(|l| l.strip_prefix("id = "))
                .unwrap()
                .trim_matches('"')
                .to_string();
        }
        let f = files
            .iter()
            .find(|f| f.contains(&format!("id = \"{at}\"")))
            .unwrap();
        let tags = f
            .lines()
            .find_map(|l| l.strip_prefix("tags = "))
            .unwrap_or("[]");
        let tags: Vec<String> = tags
            .trim_matches(['[', ']'])
            .split(',')
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let body = f.splitn(3, "+++").nth(2).unwrap_or("").to_string();
        json!({"tags": tags, "body": body})
    }
    fn status_of(&self, id: &str) -> String {
        let r = self.live(id);
        r["tags"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|t| t.as_str().unwrap().strip_prefix("status-"))
            .unwrap()
            .to_string()
    }
    /// Intent record files the last commit added.
    fn committed_records(&self) -> Vec<String> {
        self.git(&[
            "show",
            "--name-only",
            "--diff-filter=A",
            "--format=",
            "HEAD",
            "--",
            ".ktesio/intents",
        ])
        .lines()
        .map(str::to_string)
        .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn plan(r: &Repo, intent: &str, file: &str) -> Value {
    r.ok(
        &["plan", "--json"],
        &json!({"intent": intent, "tasks": [
            {"goal": "Make it work", "files": [file], "check": format!("test -f {file}"), "acs": ["ac1"]}
        ]})
        .to_string(),
    )
}

/// int-qn0s8w#ac1: with no `[[status]]`, plan and `verify --commit` write
/// no restate record and their replies carry no moves.
#[test]
fn no_status_table_writes_no_moves() {
    let r = Repo::new("default", "");
    r.intent("int-a00001", "2026-12-01", "open", "");
    r.commit("records");
    let p = plan(&r, "int-a00001", "tests/a.rs");
    assert!(p.get("moved").is_none(), "{p}");
    r.put("tests/a.rs", "// int-a00001#ac1\n");
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert!(v.get("moved").is_none(), "{v}");
    assert!(r.committed_records().is_empty());
    assert_eq!(r.status_of("int-a00001"), "open");
}

/// int-qn0s8w#ac1: statuses without any `on` behave the same.
#[test]
fn statuses_without_on_write_no_moves() {
    let statuses = MOVES
        .lines()
        .filter(|l| !l.starts_with("on = "))
        .collect::<Vec<_>>()
        .join("\n");
    let r = Repo::new("no-on", &statuses);
    r.intent("int-a00002", "2026-12-01", "in-progress", "");
    r.commit("records");
    let p = plan(&r, "int-a00002", "tests/a2.rs");
    assert!(p.get("moved").is_none(), "{p}");
    r.put("tests/a2.rs", "// int-a00002#ac1\n");
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert!(v.get("moved").is_none(), "{v}");
    assert!(r.committed_records().is_empty());
    assert_eq!(r.status_of("int-a00002"), "in-progress");
}

/// int-qn0s8w#ac4, int-qn0s8w#ac5: `plan` moves a ready-for-dev intent to
/// in-progress, and the `verify --commit` that cites its last check moves
/// it to review; that commit carries both records, marked
/// `moved-by-ktb` with their `Moved:` lines. Citations of the old id still count.
#[test]
fn plan_and_verify_move_in_the_task_commit() {
    let r = Repo::new("plan-verify", MOVES);
    r.intent("int-b00001", "2026-12-01", "ready-for-dev", "");
    r.commit("records");
    let p = plan(&r, "int-b00001", "tests/b.rs");
    let m = &p["moved"][0];
    assert_eq!(
        (m["from"].as_str(), m["to"].as_str(), m["event"].as_str()),
        (Some("ready-for-dev"), Some("in-progress"), Some("planned")),
        "{p}"
    );
    let planned = m["path"].as_str().unwrap().to_string();
    assert_eq!(r.status_of("int-b00001"), "in-progress");
    let body = r.live("int-b00001")["body"].as_str().unwrap().to_string();
    assert!(
        body.contains(&format!(
            "Moved: ready-for-dev -> in-progress on planned ({})",
            p["slice"].as_str().unwrap()
        )),
        "{body}"
    );

    r.put("tests/b.rs", "// int-b00001#ac1\n");
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    let m = &v["moved"][0];
    assert_eq!(
        (m["from"].as_str(), m["to"].as_str(), m["event"].as_str()),
        (Some("in-progress"), Some("review"), Some("built")),
        "{v}"
    );
    let added = r.committed_records();
    assert!(added.contains(&planned), "{added:?}");
    assert!(
        added.contains(&m["path"].as_str().unwrap().to_string()),
        "{added:?}"
    );
    assert!(r.git(&["status", "--porcelain"]).trim().is_empty());
    let live = r.live("int-b00001");
    let tags: Vec<&str> = live["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert!(
        tags.contains(&"status-review") && tags.contains(&"moved-by-ktb"),
        "{tags:?}"
    );
    let body = live["body"].as_str().unwrap();
    assert!(
        body.matches("Moved:").count() == 1
            && body.contains("Moved: in-progress -> review on built"),
        "{body}"
    );
    assert_eq!(r.status_of("int-b00001"), "review");
}

/// int-qn0s8w#ac6: a person moves the intent back to in-progress after its
/// checks were cited: later `verify --commit` runs leave it.
#[test]
fn a_hand_move_back_stays() {
    let r = Repo::new("hand-back", MOVES);
    r.intent("int-c00001", "2026-12-01", "in-progress", "");
    r.commit("records");
    r.put("tests/c.rs", "// int-c00001#ac1\n");
    r.git(&["add", "tests/c.rs"]);
    let v = r.ok(&["verify", "cite c", "--commit", "--tracked", "--json"], "");
    assert_eq!(v["moved"][0]["to"], "review", "{v}");
    r.ok(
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
    let live = r.live("int-c00001");
    assert!(!live["tags"].to_string().contains("moved-by-ktb"), "{live}");
    assert!(!live["body"].as_str().unwrap().contains("Moved:"));
    r.commit("back to work");
    r.put("src/b.txt", "two\n");
    r.git(&["add", "src/b.txt"]);
    let v = r.ok(&["verify", "more", "--commit", "--tracked", "--json"], "");
    assert!(v.get("moved").is_none(), "{v}");
    assert_eq!(r.status_of("int-c00001"), "in-progress");
}

/// A task stopped with its retries spent fires `task-stopped`, and
/// `plan --close` fires `slice-closed`.
#[test]
fn stopped_task_and_closed_slice_move() {
    let r = Repo::new("events", MOVES);
    r.intent("int-e00003", "2026-12-03", "in-progress", "");
    r.intent("int-e00004", "2026-12-04", "spec", "");
    r.commit("records");
    let p = plan(&r, "int-e00003", "tests/never.rs");
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    let mut last = Value::Null;
    for _ in 0..4 {
        last = serde_json::from_slice(&r.run(&["verify", &t, "--json"], "").stdout).unwrap();
        if last["next"] == "stop" {
            break;
        }
    }
    assert_eq!(last["next"], "stop", "{last}");
    assert_eq!(last["moved"][0]["to"], "blocked", "{last}");
    assert_eq!(last["moved"][0]["event"], "task-stopped");
    assert_eq!(r.status_of("int-e00003"), "blocked");

    let p = plan(&r, "int-e00004", "tests/e4.rs");
    assert!(p.get("moved").is_none(), "spec has no planned move: {p}");
    let c = r.ok(
        &["plan", "--close", p["slice"].as_str().unwrap(), "--json"],
        "",
    );
    assert_eq!(c["moved"][0]["event"], "slice-closed", "{c}");
    assert_eq!(c["moved"][0]["to"], "review");
    assert_eq!(r.status_of("int-e00004"), "review");
}

/// The slice's last task closes it: `slice-closed` rides in that commit.
#[test]
fn last_task_closes_the_slice() {
    let r = Repo::new("last-task", MOVES);
    r.intent("int-f00001", "2026-12-01", "spec", "");
    r.commit("records");
    let p = r.ok(
        &["plan", "--json"],
        &json!({"intent": "int-f00001", "tasks": [
            {"goal": "one", "files": ["src/f1.txt"], "check": "test -f src/f1.txt"},
            {"goal": "two", "files": ["src/f2.txt"], "check": "test -f src/f2.txt"}
        ]})
        .to_string(),
    );
    r.put("src/f1.txt", "1\n");
    let v = r.ok(
        &[
            "verify",
            p["tasks"][0]["id"].as_str().unwrap(),
            "--commit",
            "--json",
        ],
        "",
    );
    assert!(v.get("moved").is_none(), "{v}");
    r.put("src/f2.txt", "2\n");
    let v = r.ok(
        &[
            "verify",
            p["tasks"][1]["id"].as_str().unwrap(),
            "--commit",
            "--json",
        ],
        "",
    );
    assert_eq!(v["moved"][0]["event"], "slice-closed", "{v}");
    assert!(
        r.committed_records()
            .contains(&v["moved"][0]["path"].as_str().unwrap().to_string()),
        "{v}"
    );
    assert_eq!(r.status_of("int-f00001"), "review");
}

/// A failed commit removes the moves it wrote and leaves the index and
/// the tree as they were, plan's pending move included.
#[test]
fn a_failed_commit_rolls_the_moves_back() {
    let r = Repo::new("rollback", MOVES);
    r.intent("int-g00001", "2026-12-01", "ready-for-dev", "");
    r.commit("records");
    let p = plan(&r, "int-g00001", "tests/g.rs");
    let pending = p["moved"][0]["path"].as_str().unwrap().to_string();
    r.put("tests/g.rs", "// int-g00001#ac1\n");
    let hook = r.root().join(".git/hooks/pre-commit");
    let seen = r.dir.join("staged-at-commit.txt");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\ngit diff --cached --name-only > '{}'\nexit 1\n",
            seen.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let tree = || r.git(&["status", "--porcelain", "--untracked-files=all"]);
    let before = tree();
    let staged = r.git(&["diff", "--cached", "--name-only"]);
    let files = || {
        let mut v: Vec<_> = std::fs::read_dir(r.root().join(".ktesio/intents"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        v.sort();
        v
    };
    let names = files();
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let o = r.run(&["verify", t, "--commit", "--json"], "");
    assert!(
        !o.status.success(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    // The commit was reached with both intent records staged: plan's move
    // and the built -> review move, so the rollback had something to undo.
    let at_commit = std::fs::read_to_string(&seen).unwrap();
    assert!(at_commit.contains(&pending), "{at_commit}");
    let intents = at_commit
        .lines()
        .filter(|l| l.starts_with(".ktesio/intents/"))
        .count();
    assert!(intents >= 2, "{at_commit}");
    assert_eq!(tree(), before);
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), staged);
    assert_eq!(files(), names);
    assert!(r.root().join(&pending).exists());
}

/// int-qn0s8w#ac6: `plan --close` on a slice already closed fires nothing,
/// so a person's move back from review stays.
#[test]
fn closing_a_closed_slice_moves_nothing() {
    let r = Repo::new("close-twice", MOVES);
    r.intent("int-h00001", "2026-12-01", "spec", "");
    r.commit("records");
    let p = plan(&r, "int-h00001", "tests/h.rs");
    let slice = p["slice"].as_str().unwrap().to_string();
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["moved"][0]["to"], "review", "{c}");
    r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-h00001",
            "--state",
            "spec",
            "--json",
        ],
        "",
    );
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert!(c.get("moved").is_none(), "{c}");
    assert_eq!(r.status_of("int-h00001"), "spec");
}

/// int-qn0s8w#ac5: a person's uncommitted edit to a tracked file that
/// cites the intent's last check is not in the task's commit, so it fires
/// no move there.
#[test]
fn an_unrelated_uncommitted_citation_moves_nothing() {
    let r = Repo::new(
        "unrelated",
        &format!(
            "{MOVES}\n[[status]]\nname = \"drafting\"\non = {{ checks-cited = \"review\" }}\n"
        ),
    );
    r.put(
        ".ktesio/intents/int-j00001.md",
        "+++\nid = \"int-j00001\"\nkind = \"intent\"\ntitle = \"Work int-j00001\"\ncreated = \"2026-12-01\"\ntags = [\"status-drafting\"]\n+++\n\nWhy.\nac1: it works\nac2: it also works\n",
    );
    r.commit("records");
    // Someone else's new file, not staged and not this task's: it cites
    // ac2. Untracked, so it leaves the commit out without holding it
    // (int-fgx9yp#ac3).
    r.put("notes/other.txt", "// int-j00001#ac2\n");
    let p = plan(&r, "int-j00001", "tests/i.rs");
    r.put("tests/i.rs", "// int-j00001#ac1\n");
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert!(v.get("moved").is_none(), "{v}");
    assert_eq!(r.status_of("int-j00001"), "drafting");
}
