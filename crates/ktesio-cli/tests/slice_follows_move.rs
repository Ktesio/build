//! A status move gives an intent a new id with the same text; the slice
//! built for it follows that id, and says so (#265).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

/// Moves as heronis.run's statuses have them: planning a slice for a ready
/// intent moves it to in-progress, and the commit that cites its last check
/// to review, each under a new id.
const MOVES: &str = r#"
[[status]]
name = "ready-for-dev"
on = { planned = "in-progress" }
[[status]]
name = "in-progress"
active = true
on = { built = "review" }
[[status]]
name = "review"
next = false
[[status]]
name = "done"
done = true
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, the statuses above and one ready intent
    /// `int-aaaaaa` with two checks.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-slice-move-{name}-{}", std::process::id()));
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
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{MOVES}"),
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\ntags = [\"status-ready-for-dev\"]\n+++\n\nWhy.\nac1: b works\nac2: c works\n",
        );
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
        // A command may not read stdin.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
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
    /// Plan two tasks for `int-aaaaaa`, one check each.
    fn plan(&self) -> Value {
        let tasks = json!({"intent": "int-aaaaaa", "tasks": [
            {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt", "acs": ["ac1"]},
            {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt", "acs": ["ac2"]},
        ]});
        self.ok(&["plan", "--json"], &tasks.to_string())
    }
    /// The intent the run state holds for `slice`.
    fn slice_intent(&self, slice: &str) -> String {
        let c = Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(10)).unwrap();
        c.query_row("SELECT intent FROM slices WHERE id=?1", [slice], |r| {
            r.get(0)
        })
        .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// int-teqmv9#ac1: plan's `planned` move gives the intent a new id; the
/// slice holds the new id, and the reply's `slice_intent` says so.
/// int-teqmv9#ac4: `status` resumes that open slice, for the new id.
#[test]
fn plan_carries_the_slice_to_the_moved_intent() {
    let r = Repo::new("plan");
    let p = r.plan();
    let slice = s(&p["slice"]).to_string();
    let new = s(&p["moved"][0]["id"]).to_string();
    assert_eq!(p["moved"][0]["from_id"], "int-aaaaaa", "{p}");
    assert_eq!(
        p["slice_intent"],
        json!({"from": "int-aaaaaa", "to": new}),
        "{p}"
    );
    assert_eq!(r.slice_intent(&slice), new);
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(st["next"]["cmd"], format!("ktb run {slice}"), "{st}");
    assert!(
        s(&st["next"]["why"]).contains(&format!("for {new}")),
        "{st}"
    );
}

/// int-teqmv9#ac2: verify asks for citations of the live id and takes a
/// test written before the move that cites the old one; its commit names
/// the live id, and holds a record that links the old id.
#[test]
fn verify_takes_citations_of_either_id() {
    let r = Repo::new("cite");
    let p = r.plan();
    let new = s(&p["moved"][0]["id"]).to_string();
    let (t1, t2) = (s(&p["tasks"][0]["id"]), s(&p["tasks"][1]["id"]));
    let d = r.ok(
        &[
            "record",
            "decision",
            "--title",
            "B lives in its own file",
            "--link",
            "implements:int-aaaaaa",
            "--json",
        ],
        "Why: it keeps a small.\n",
    );
    r.put("src/b.txt", "b\n");
    let v = r.run(&["verify", t1, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&v.stdout).unwrap();
    assert_eq!(v["pass"], false, "{v}");
    assert!(s(&v["failure"]).contains(&format!("{new}#ac1")), "{v}");
    // The old id, as a test written before the move cites it.
    r.put("tests/b.sh", "# int-aaaaaa#ac1\ntest -f src/b.txt\n");
    r.git(&["add", "tests/b.sh"]);
    let v = r.ok(&["verify", t1, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let held = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert!(held.contains(s(&d["path"])), "{held}");
    assert!(
        r.git(&["log", "-1", "--format=%B"])
            .contains(&format!("Ktesio-Intent: {new}\n")),
        "{}",
        r.git(&["log", "-1", "--format=%B"])
    );
    // The live id. This commit cites the last check: the `built` move gives
    // the intent another id, and the slice follows it.
    r.put("src/c.txt", "c\n");
    r.put("tests/c.sh", &format!("# {new}#ac2\ntest -f src/c.txt\n"));
    r.git(&["add", "tests/c.sh"]);
    let v = r.ok(&["verify", t2, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let review = s(&v["moved"][0]["id"]).to_string();
    assert_eq!(v["moved"][0]["to"], "review", "{v}");
    assert_eq!(v["slice_intent"], json!({"from": new, "to": review}), "{v}");
    assert_eq!(r.slice_intent(s(&p["slice"])), review);
}

/// The live id `--state` gives the intent `id`.
fn restate(r: &Repo, id: &str, state: &str) -> String {
    let out = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            id,
            "--state",
            state,
            "--json",
        ],
        "",
    );
    s(&out["id"]).to_string()
}

/// int-teqmv9#ac4: `status` reads a slice that still holds an id a
/// `--state` restatement replaced as the live id, and offers to resume it.
#[test]
fn status_resumes_a_slice_on_a_replaced_id() {
    let r = Repo::new("status");
    let p = r.plan();
    let slice = s(&p["slice"]).to_string();
    let moved = s(&p["moved"][0]["id"]).to_string();
    let now = restate(&r, &moved, "review");
    assert_eq!(r.slice_intent(&slice), moved);
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(st["next"]["cmd"], format!("ktb run {slice}"), "{st}");
    assert!(
        s(&st["next"]["why"]).contains(&format!("for {now}")),
        "{st}"
    );
}

/// int-teqmv9#ac6: after a `--state` restatement, planning the same tasks
/// again finds the slice instead of opening a second one, and `plan
/// --close` carries the slice too; both say so.
#[test]
fn plan_finds_and_closes_the_carried_slice() {
    let r = Repo::new("replan");
    let p = r.plan();
    let slice = s(&p["slice"]).to_string();
    let moved = s(&p["moved"][0]["id"]).to_string();
    let now = restate(&r, &moved, "review");
    let again = r.plan();
    assert_eq!(again["slice"], slice.as_str(), "{again}");
    assert_eq!(
        again["slice_intent"],
        json!({"from": moved, "to": now}),
        "{again}"
    );
    assert_eq!(r.slice_intent(&slice), now);

    let later = restate(&r, &now, "in-progress");
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["status"], "closed", "{c}");
    assert_eq!(c["slice_intent"], json!({"from": now, "to": later}), "{c}");
    assert_eq!(r.slice_intent(&slice), later);
}

/// int-teqmv9#ac3: a person's `--state` restatement mid-slice gives the
/// intent another id; the next verify carries the slice to it and says so.
#[test]
fn verify_carries_the_slice_after_a_restatement() {
    let r = Repo::new("state");
    let p = r.plan();
    let slice = s(&p["slice"]).to_string();
    let moved = s(&p["moved"][0]["id"]).to_string();
    let out = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &moved,
            "--state",
            "review",
            "--json",
        ],
        "",
    );
    let now = s(&out["id"]).to_string();
    r.put("src/b.txt", "b\n");
    r.put("tests/b.sh", "# int-aaaaaa#ac1\ntest -f src/b.txt\n");
    let v = r.ok(&["verify", s(&p["tasks"][0]["id"]), "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["slice_intent"], json!({"from": moved, "to": now}), "{v}");
    assert_eq!(r.slice_intent(&slice), now);
}

/// int-teqmv9#ac5: an intent rewritten with another body is not followed:
/// the slice keeps the id whose checks it was planned against.
#[test]
fn a_rewrite_is_not_followed() {
    let r = Repo::new("rewrite");
    let p = r.plan();
    let slice = s(&p["slice"]).to_string();
    let moved = s(&p["moved"][0]["id"]).to_string();
    r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &moved,
            "--title",
            "Work A, again",
            "--json",
        ],
        "Other words.\nac1: something else\n",
    );
    r.put("src/b.txt", "b\n");
    r.put("tests/b.sh", &format!("# {moved}#ac1\ntest -f src/b.txt\n"));
    let v = r.ok(&["verify", s(&p["tasks"][0]["id"]), "--json"], "");
    assert!(v.get("slice_intent").is_none(), "{v}");
    assert_eq!(r.slice_intent(&slice), moved);
}
