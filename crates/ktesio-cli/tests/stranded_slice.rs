//! A slice whose intent was rewritten with another body is stranded: `status`
//! names it and how to close it. One whose intent only moved by status is
//! carried as before (dec-1tvwj2).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// Statuses with no moves, so planning and verifying leave the intent's id
/// alone and only a person's `--state` or rewrite gives it a new one.
const STATUSES: &str = r#"
[[status]]
name = "ready"
[[status]]
name = "in-progress"
active = true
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
            std::env::temp_dir().join(format!("ktesio-stranded-{name}-{}", std::process::id()));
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
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{STATUSES}"),
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\ntags = [\"status-ready\"]\n+++\n\nWhy.\nac1: b works\nac2: c works\n",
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
    /// Plan, then verify and commit the first task: one done, one planned.
    fn half_built(&self) -> String {
        let p = self.plan();
        self.put("src/b.txt", "b\n");
        self.put("tests/b.sh", "# int-aaaaaa#ac1\ntest -f src/b.txt\n");
        self.git(&["add", "tests/b.sh"]);
        let v = self.ok(
            &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
            "",
        );
        assert_eq!(v["pass"], true, "{v}");
        s(&p["slice"]).to_string()
    }
    /// Rewrite `id` with another body; the live id.
    fn rewrite(&self, id: &str) -> String {
        let out = self.ok(
            &[
                "record",
                "intent",
                "--supersedes",
                id,
                "--title",
                "Work A, again",
                "--json",
            ],
            "Other words.\nac1: something else\n",
        );
        s(&out["id"]).to_string()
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

/// int-bm9mtg#ac1: a slice whose intent was rewritten with another body is
/// named by `status`: `next` closes it, and says which intents are involved.
#[test]
fn status_names_a_slice_stranded_by_a_rewrite() {
    let r = Repo::new("ac1");
    let slice = r.half_built();
    let live = r.rewrite("int-aaaaaa");
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(
        st["next"]["cmd"],
        format!("ktb plan --close {slice}"),
        "{st}"
    );
    assert!(s(&st["next"]["action"]).contains("stranded"), "{st}");
    let why = s(&st["next"]["why"]);
    for id in [slice.as_str(), "int-aaaaaa", live.as_str()] {
        assert!(why.contains(id), "{st}");
    }
    assert!(why.contains("close it, or plan"), "{st}");
}

/// int-bm9mtg#ac2: `status --left` lists the stranded slice with its done
/// and unfinished task counts.
#[test]
fn left_lists_the_stranded_slice_with_its_counts() {
    let r = Repo::new("ac2");
    let slice = r.half_built();
    let live = r.rewrite("int-aaaaaa");
    let st = r.ok(&["status", "--left", "--json"], "");
    let l = &st["left"]["slice"];
    assert_eq!(l["id"], slice.as_str(), "{st}");
    assert_eq!(l["intent"], "int-aaaaaa", "{st}");
    assert_eq!(l["done"], 1, "{st}");
    assert_eq!(l["unfinished"], 1, "{st}");
    assert_eq!(l["stranded"], true, "{st}");
    assert_eq!(l["live"], live.as_str(), "{st}");
}

/// int-bm9mtg#ac3: an intent restated by status only is carried as before:
/// `status` offers to resume the slice and never calls it stranded.
#[test]
fn a_status_only_restatement_is_not_stranded() {
    let r = Repo::new("ac3");
    let slice = r.half_built();
    let out = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-aaaaaa",
            "--state",
            "in-progress",
            "--json",
        ],
        "",
    );
    let now = s(&out["id"]);
    for args in [
        &["status", "--json"][..],
        &["status", "--left", "--json"][..],
    ] {
        let st = r.ok(args, "");
        assert_eq!(st["next"]["cmd"], format!("ktb run {slice}"), "{st}");
        assert_eq!(st["next"]["action"], "resume the open slice", "{st}");
        assert!(
            s(&st["next"]["why"]).contains(&format!("for {now}")),
            "{st}"
        );
        assert!(!st.to_string().contains("stranded"), "{st}");
    }
}

/// int-bm9mtg#ac4: after `ktb plan --close`, `status` no longer names the
/// slice.
#[test]
fn closing_the_stranded_slice_ends_the_mention() {
    let r = Repo::new("ac4");
    let slice = r.half_built();
    let live = r.rewrite("int-aaaaaa");
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["status"], "closed", "{c}");
    for args in [
        &["status", "--json"][..],
        &["status", "--left", "--json"][..],
    ] {
        let st = r.ok(args, "");
        assert!(!st.to_string().contains(&slice), "{st}");
        assert!(!st.to_string().contains("stranded"), "{st}");
        assert_eq!(st["next"]["cmd"], format!("/ktb-build {live}"), "{st}");
    }
}
