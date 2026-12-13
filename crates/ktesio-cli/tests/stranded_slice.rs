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

/// Statuses where closing a slice moves a `spec` intent to `review`.
const MOVING: &str = r#"
[[status]]
name = "spec"
on = { slice-closed = "review", task-stopped = "blocked" }
[[status]]
name = "review"
next = false
[[status]]
name = "blocked"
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
        Repo::with(name, STATUSES, "ready")
    }
    /// As `new`, with `statuses` and the intent tagged `status-<tag>`.
    fn with(name: &str, statuses: &str, tag: &str) -> Repo {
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
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{statuses}"),
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            &format!(
                "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\ntags = [\"status-{tag}\"]\n+++\n\nWhy.\nac1: b works\nac2: c works\n"
            ),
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
    /// `ktb` at a terminal (a pty from `script`): what the person sees.
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin.to_string())
                .chain(args.iter().map(|a| a.to_string()))
                .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let o = c
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
            .wait_with_output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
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
        self.half_built_ids().0
    }
    /// As `half_built`: the slice and the id of the task still planned.
    fn half_built_ids(&self) -> (String, String) {
        let p = self.plan();
        self.put("src/b.txt", "b\n");
        self.put("tests/b.sh", "# int-aaaaaa#ac1\ntest -f src/b.txt\n");
        self.git(&["add", "tests/b.sh"]);
        let v = self.ok(
            &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
            "",
        );
        assert_eq!(v["pass"], true, "{v}");
        (
            s(&p["slice"]).to_string(),
            s(&p["tasks"][1]["id"]).to_string(),
        )
    }
    /// Rewrite `id` with another body; the live id.
    fn rewrite(&self, id: &str) -> String {
        self.rewrite_with(id, &[])
    }
    /// As `rewrite`, with more `record` flags.
    fn rewrite_with(&self, id: &str, more: &[&str]) -> String {
        let mut args = vec![
            "record",
            "intent",
            "--supersedes",
            id,
            "--title",
            "Work A, again",
        ];
        args.extend_from_slice(more);
        args.push("--json");
        let out = self.ok(&args, "Other words.\nac1: something else\n");
        s(&out["id"]).to_string()
    }
    /// Restate the intent `id` in status `state`, saying the same; the new id.
    fn restate(&self, id: &str, state: &str) -> String {
        let out = self.ok(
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
    /// Verify `task` until it stops (its check never passes).
    fn stop(&self, task: &str) {
        let mut last = Value::Null;
        for _ in 0..6 {
            last = serde_json::from_slice(&self.run(&["verify", task, "--json"], "").stdout)
                .unwrap_or(Value::Null);
            if last["next"] == "stop" {
                return;
            }
        }
        panic!("task never stopped: {last}");
    }
    /// The status tags line of the intent record `id`.
    fn tag_of(&self, id: &str) -> String {
        let text =
            std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap();
        text.lines()
            .find(|l| l.starts_with("tags"))
            .unwrap_or_default()
            .to_string()
    }
    /// Intent record files in `.ktesio/intents`, sorted.
    fn intents(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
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

/// int-bm9mtg#ac4: closing a slice stranded by a rewrite fires no
/// `slice-closed` move: the live intent is not what the slice built. A slice
/// whose intent is the live one still moves it.
#[test]
fn closing_a_stranded_slice_moves_no_status() {
    let r = Repo::with("ac4-move", MOVING, "spec");
    let slice = r.half_built();
    let live = r.rewrite_with("int-aaaaaa", &["--tag", "status-spec"]);
    let before = r.git(&["status", "--porcelain", "--", ".ktesio"]);
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["status"], "closed", "{c}");
    assert!(c.get("moved").is_none_or(|m| m == &json!([])), "{c}");
    // Said, not silent: nothing moved because of the rewrite.
    let warn = c["warn"].to_string();
    assert!(warn.contains(&slice) && warn.contains("int-aaaaaa"), "{c}");
    assert!(
        warn.contains(&live) && warn.contains("no slice-closed move"),
        "{c}"
    );
    assert_eq!(
        r.git(&["status", "--porcelain", "--", ".ktesio"]),
        before,
        "no record written for the live intent"
    );
    let st = r.ok(&["status", "--json"], "");
    assert!(!st.to_string().contains("stranded"), "{st} {live}");
}

/// A slice that is not stranded still fires `slice-closed` on close.
#[test]
fn closing_a_carried_slice_still_moves_its_intent() {
    let r = Repo::with("close-move", MOVING, "spec");
    let slice = r.half_built();
    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["moved"][0]["event"], "slice-closed", "{c}");
    assert_eq!(c["moved"][0]["to"], "review", "{c}");
}

/// int-bm9mtg#ac4: verifying the last task of a stranded slice fires no
/// `slice-closed` move on the live intent either: the slice never built it,
/// and no record for it rides in the commit.
#[test]
fn verifying_the_last_task_of_a_stranded_slice_moves_nothing() {
    let r = Repo::with("ac4-verify", MOVING, "spec");
    let (slice, task) = r.half_built_ids();
    let live = r.rewrite_with("int-aaaaaa", &["--tag", "status-spec"]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "rewrite"]);
    let before = r.intents();
    r.put("src/c.txt", "c\n");
    r.put("tests/c.sh", "# int-aaaaaa#ac2\ntest -f src/c.txt\n");
    r.git(&["add", "tests/c.sh"]);
    let v = r.ok(&["verify", &task, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert!(v.get("moved").is_none_or(|m| m == &json!([])), "{v}");
    assert_eq!(r.intents(), before, "no intent record written: {v}");
    assert!(r.tag_of(&live).contains("status-spec"), "{v}");
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert!(!files.contains(".ktesio/intents"), "{files}");
    // The slice is finished, so `status` has nothing to say about it.
    let st = r.ok(&["status", "--json"], "");
    assert!(!st.to_string().contains(&slice), "{st}");
}

/// int-bm9mtg#ac4: a task of a stranded slice that stops fires no
/// `task-stopped` move on the live intent. With nothing planned, the slice
/// is still named, so it is not lost.
#[test]
fn a_stopped_task_of_a_stranded_slice_moves_nothing_and_is_named() {
    let r = Repo::with("ac4-stop", MOVING, "spec");
    let (slice, task) = r.half_built_ids();
    let live = r.rewrite_with("int-aaaaaa", &["--tag", "status-spec"]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "rewrite"]);
    let before = r.intents();
    r.stop(&task);
    assert_eq!(r.intents(), before, "no intent record written");
    assert!(r.tag_of(&live).contains("status-spec"));
    for args in [
        &["status", "--json"][..],
        &["status", "--left", "--json"][..],
    ] {
        let st = r.ok(args, "");
        assert_eq!(
            st["next"]["cmd"],
            format!("ktb plan --close {slice}"),
            "{st}"
        );
    }
    let st = r.ok(&["status", "--left", "--json"], "");
    let l = &st["left"]["slice"];
    assert_eq!(l["planned"], 0, "{st}");
    assert_eq!(l["stopped"], 1, "{st}");
    assert_eq!(l["unfinished"], 1, "{st}");
    assert_eq!(l["stranded"], true, "{st}");
}

/// A slice that is not stranded and has nothing planned is not offered, as
/// before: only a stranded one is named with every task stopped.
#[test]
fn a_carried_slice_with_only_a_stopped_task_is_not_named() {
    let r = Repo::new("stopped-carried");
    let (slice, task) = r.half_built_ids();
    r.stop(&task);
    let st = r.ok(&["status", "--left", "--json"], "");
    assert!(!st.to_string().contains(&slice), "{st}");
}

/// int-bm9mtg#ac4: re-planning a stranded slice under another intent is
/// refused, since the slice would keep its own; under its own, or none, it
/// goes on.
#[test]
fn replanning_a_stranded_slice_under_another_intent_is_refused() {
    let r = Repo::new("replan");
    let slice = r.half_built();
    let live = r.rewrite("int-aaaaaa");
    let tasks = json!([
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt", "acs": ["ac1"]},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt", "acs": ["ac2"]},
    ]);
    let o = r.run(
        &["plan", "--json"],
        &json!({"slice": slice, "intent": live, "tasks": tasks}).to_string(),
    );
    assert!(!o.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stderr),
        String::from_utf8_lossy(&o.stdout)
    );
    let want = format!(
        "slice {slice} is for int-aaaaaa (rewritten as {live}); close it with `ktb plan --close {slice}` and plan {live}"
    );
    assert!(text.contains(&want), "{text}");
    // Nothing changed: the slice still names its own intent.
    let st = r.ok(&["status", "--left", "--json"], "");
    assert_eq!(st["left"]["slice"]["intent"], "int-aaaaaa", "{st}");
    // Its own intent, or none, is a re-plan as ever.
    for intent in [json!("int-aaaaaa"), Value::Null] {
        let mut a = json!({"slice": slice, "tasks": tasks});
        if !intent.is_null() {
            a["intent"] = intent;
        }
        let p = r.ok(&["plan", "--json"], &a.to_string());
        assert_eq!(p["slice"], slice.as_str(), "{p}");
    }
}

/// Round-1 wording: the live intent is already done, so `why` says so and
/// does not offer to plan it.
#[test]
fn why_says_the_live_intent_is_already_done() {
    let r = Repo::new("why-done");
    let slice = r.half_built();
    let live = r.restate(&r.rewrite("int-aaaaaa"), "done");
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(
        st["next"]["cmd"],
        format!("ktb plan --close {slice}"),
        "{st}"
    );
    let why = s(&st["next"]["why"]);
    assert!(why.contains(&format!("{live} is already done")), "{st}");
    assert!(!why.contains("or plan"), "{st}");
}

/// Round-1 wording: the live intent is held, so `why` says so.
#[test]
fn why_says_the_live_intent_is_held() {
    let r = Repo::with("why-held", MOVING, "spec");
    let slice = r.half_built();
    let live = r.restate(&r.rewrite("int-aaaaaa"), "review");
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(
        st["next"]["cmd"],
        format!("ktb plan --close {slice}"),
        "{st}"
    );
    let why = s(&st["next"]["why"]);
    assert!(why.contains(&format!("{live} is held")), "{st}");
    assert!(!why.contains("or plan"), "{st}");
}

/// A split: two intents supersede the stranded one, and `why` names the
/// other as well as the live one.
#[test]
fn why_names_the_other_intent_of_a_split() {
    let r = Repo::new("why-split");
    let slice = r.half_built();
    let one = r.rewrite("int-aaaaaa");
    let two = r.rewrite("int-aaaaaa");
    let st = r.ok(&["status", "--json"], "");
    let why = s(&st["next"]["why"]);
    assert!(
        why.contains(&slice) && why.contains("also supersedes it"),
        "{st}"
    );
    assert!(why.contains(&one) && why.contains(&two), "{st}");
}

/// Round-1 wording: the text form of `status --left` shows the counts and
/// the stranded line.
#[test]
fn left_text_shows_the_counts_and_the_stranded_line() {
    let r = Repo::new("left-text");
    let slice = r.half_built();
    let live = r.rewrite("int-aaaaaa");
    let text = r.tty(&["status", "--left"]);
    assert!(text.contains(&format!("open slice {slice}:")), "{text}");
    assert!(text.contains("1 done, 1 unfinished"), "{text}");
    assert!(
        text.contains(&format!("stranded: int-aaaaaa was rewritten as {live}")),
        "{text}"
    );
}
