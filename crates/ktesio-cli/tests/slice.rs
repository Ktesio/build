//! Plan and verify end to end on a real git repo: what a task's commit
//! holds, how a failure reads, verify's settings, and re-planning.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-slice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        r.put("src/a.txt", "one\n");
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
    /// Run and parse stdout as JSON, whatever the exit code.
    fn out(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        })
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
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    fn committed(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .filter(|l| !l.starts_with(".ktesio/"))
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids(plan: &Value) -> Vec<String> {
    plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect()
}

/// int-e4tm0h#ac1: drafts that were lying around before the slice stay out
/// of its commits; the task's own new files go in. int-x69hgp#ac1: a new
/// file the task does not name stays out too, and is named.
#[test]
fn untracked_drafts_stay_out_of_a_task_commit() {
    let r = Repo::new("untracked");
    r.put("drafts/october.md", "a design draft\n");
    r.put("fixture.json", "{}\n");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt", "fixture.json"], "check": "test -f src/b.txt"}
    ]}));
    let t = &ids(&p)[0];
    r.put("src/b.txt", "two\n");
    r.put("src/b_test.txt", "new, and not in the plan\n");
    // A re-plan keeps what the slice saw when it started: the draft is
    // still not the task's.
    let again = r.plan(json!({"slice": p["slice"], "amend": true, "tasks": [
        {"id": t, "check": "test -f src/b_test.txt"}
    ]}));
    assert_eq!(&ids(&again)[0], t);
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["fixture.json", "src/b.txt"], "{v}");
    assert!(
        v["flags"].to_string().contains("drafts/october.md"),
        "the file left out is named: {v}"
    );
    assert_eq!(
        v["left_out"],
        json!(["drafts/october.md", "src/b_test.txt"]),
        "{v}"
    );
    assert!(r.root().join("drafts/october.md").is_file());
    // The draft is not a change either: the done task has nothing new.
    let again = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(again["outcome"], 0, "{again}");
}

/// int-e4tm0h#ac1: with no plan to tell whose an untracked file is, a
/// commit stops before anything runs; staging says which ones belong.
#[test]
fn untracked_files_stop_an_unplanned_commit() {
    let r = Repo::new("unplanned");
    r.put("notes.md", "mine\n");
    r.put("src/c.txt", "three\n");
    let o = r.run(&["verify", "add c", "--commit", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("notes.md") && err.contains("src/c.txt") && err.contains("--tracked"),
        "{err}"
    );
    assert_eq!(r.git(&["log", "--oneline"]).lines().count(), 1);
    // Without --commit nothing is at stake, so nothing stops.
    assert_eq!(r.ok(&["verify", "add c", "--json"], "")["pass"], true);
    r.git(&["add", "src/c.txt"]);
    let v = r.ok(&["verify", "add c", "--commit", "--tracked", "--json"], "");
    assert_eq!(r.committed(), ["src/c.txt"], "{v}");
    assert!(v["flags"].to_string().contains("notes.md"), "{v}");
    assert!(r.git(&["status", "--porcelain"]).contains("?? notes.md"));
}

/// int-e4tm0h#ac2: the failure line from the middle of a long run is in the
/// reply, and the reply names the file that holds the whole output.
#[test]
fn failure_names_the_failing_line_and_the_full_log() {
    let r = Repo::new("failure");
    let noise = r#"i=0; while [ $i -lt 120 ]; do echo "test t$i ... ok"; i=$((i+1)); done"#;
    let check = format!("{noise}; echo 'test mid ... FAILED'; {noise}; exit 1");
    let p = r.plan(json!({"tasks": [{"goal": "Add b", "files": ["src/b.txt"], "check": check}]}));
    let t = &ids(&p)[0];
    r.put("src/b.txt", "two\n");
    let v = r.out(&["verify", t, "--json"], "");
    assert_eq!(v["pass"], false, "{v}");
    let f = v["failure"].as_str().unwrap();
    assert!(f.contains("test mid ... FAILED"), "{f}");
    assert!(f.lines().count() <= 43, "{f}");
    let log = format!(".ktesio/cache/logs/{t}.log");
    assert!(f.contains(&format!("full log: {log}")), "{f}");
    let saved = std::fs::read_to_string(r.root().join(&log)).unwrap();
    assert_eq!(
        saved.lines().count(),
        242,
        "command line + every output line"
    );
    // The log is cache, never part of a change.
    assert!(!r.git(&["status", "--porcelain"]).contains("logs/"));
}

/// int-e4tm0h#ac3: `[verify]` settings give the checks their environment
/// and switch the detected commands off.
#[test]
fn settings_set_env_and_drop_detected_commands() {
    let r = Repo::new("settings");
    // Detected, this would run `npm run --silent test` and fail.
    r.put("package.json", r#"{"scripts":{"test":"exit 1"}}"#);
    let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    cfg.push_str("\n[verify]\ndetect = false\ndetach = false\nenv = { KTB_LANE = \"ci\" }\n");
    r.put("ktesio.toml", &cfg);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "settings"]);
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test \"$KTB_LANE\" = ci"}
    ]}));
    r.put("src/b.txt", "two\n");
    let v = r.ok(&["verify", &ids(&p)[0], "--json"], "");
    assert_eq!(
        v["ran"].as_array().unwrap().len(),
        1,
        "only the task check: {v}"
    );
    assert!(v.get("flags").is_none(), "{v}");
}

fn statuses(r: &Repo, slice: &str) -> Vec<(String, String)> {
    r.ok(&["run", slice, "--dry-run", "--json"], "")["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["id"].as_str().unwrap().to_string(),
                t["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// int-e4tm0h#ac4: a re-plan keeps every task's id, a finished task stays
/// finished, and `amend` changes one task without naming the others.
#[test]
fn replan_keeps_ids_and_finished_tasks() {
    let r = Repo::new("replan");
    let tasks = json!([
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/nope", "depends": [0]},
        {"goal": "Add d", "files": ["src/d.txt"], "depends": [1]}
    ]);
    let p1 = r.plan(json!({"tasks": tasks}));
    let slice = p1["slice"].as_str().unwrap();
    let id = ids(&p1);
    r.put("src/b.txt", "two\n");
    assert_eq!(
        r.ok(&["verify", &id[0], "--commit", "--json"], "")["next"],
        "done"
    );

    // The whole plan again, one check changed: same ids, and the first
    // task is still done, so status has no finished work left to point at.
    let mut again = tasks.clone();
    again[1]["check"] = json!("test -f src/c.txt");
    let p2 = r.plan(json!({"slice": slice, "tasks": again}));
    assert_eq!(ids(&p2), id, "{p2}");
    assert_eq!(p2["tasks"][0]["status"], "done", "{p2}");
    assert!(p2["tasks"][1].get("status").is_none(), "{p2}");
    let st = statuses(&r, slice);
    assert_eq!(st.len(), 3, "no copies: {st:?}");
    assert_eq!(st[0], (id[0].clone(), "done".to_string()));
    let status = r.ok(&["status", "--json"], "");
    assert!(status["next"].to_string().contains("2 planned"), "{status}");

    // Amend: only the task that changes is sent.
    let p3 = r.plan(json!({"slice": slice, "amend": true, "tasks": [
        {"id": id[2], "check": "test -f src/d.txt"},
        {"goal": "Add e", "files": ["src/e.txt"], "depends": [id[2]]}
    ]}));
    assert_eq!(ids(&p3)[..3], id[..], "{p3}");
    assert_eq!(p3["tasks"].as_array().unwrap().len(), 4, "{p3}");
    assert_eq!(p3["tasks"][2]["goal"], "Add d", "unset fields stay: {p3}");
    assert!(p3["tasks"][3]["group"].as_u64() > p3["tasks"][2]["group"].as_u64());
    // The amended check is the one verify runs.
    r.put("src/c.txt", "three\n");
    assert_eq!(
        r.ok(&["verify", &id[1], "--commit", "--json"], "")["next"],
        "done"
    );
    r.put("src/d.txt", "four\n");
    let v = r.ok(&["verify", &id[2], "--commit", "--json"], "");
    assert_eq!(v["ran"][0]["cmd"], "test -f src/d.txt", "{v}");

    // A done task is history: amending it is refused.
    let o = r.run(
        &["plan", "--json"],
        &json!({"slice": slice, "amend": true, "tasks": [{"id": id[0], "check": "true"}]})
            .to_string(),
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("is done"));
}

/// int-e4tm0h#ac4: a task that failed keeps its attempts across a re-plan
/// unless the plan changes it; a changed or stopped one starts over.
#[test]
fn replan_restarts_only_what_changed() {
    let r = Repo::new("replan-attempts");
    let tasks = json!([{"goal": "Add b", "files": ["src/b.txt"], "check": "false"}]);
    let p1 = r.plan(json!({"tasks": tasks}));
    let slice = p1["slice"].as_str().unwrap();
    let t = &ids(&p1)[0];
    r.put("src/b.txt", "two\n");
    assert_eq!(r.out(&["verify", t, "--json"], "")["next"], "retry");
    let p2 = r.plan(json!({"slice": slice, "tasks": tasks}));
    assert_eq!(
        (&ids(&p2)[0], &p2["tasks"][0]["status"]),
        (t, &json!("failed"))
    );
    assert_eq!(r.out(&["verify", t, "--json"], "")["next"], "escalate");
    // A new check is a new start: the next failure is a first one again.
    let p3 = r.plan(
        json!({"slice": slice, "amend": true, "tasks": [{"id": t, "check": "test -f nope"}]}),
    );
    assert!(p3["tasks"][0].get("status").is_none(), "{p3}");
    assert_eq!(r.out(&["verify", t, "--json"], "")["next"], "retry");
}

/// int-e4tm0h#ac5: tasks can carry an `id`, and `depends` (and a call's)
/// may name earlier tasks by that id or by position.
#[test]
fn replan_input_takes_ids_for_tasks_and_depends() {
    let r = Repo::new("replan-ids");
    let p = r.plan(json!({
        "tasks": [
            {"id": "model", "goal": "Add the model", "files": ["src/m.txt"]},
            {"id": "api", "goal": "Add the API", "files": ["src/api.txt"], "depends": ["model"]},
            {"goal": "Document it", "files": ["docs/api.md"], "depends": ["api", 0]}
        ],
        "calls": [{"text": "Name the route /v1/things", "confidence": 0.95, "depends": ["api"],
                   "recommend": "/v1/things"}]
    }));
    let g: Vec<u64> = p["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["group"].as_u64().unwrap())
        .collect();
    assert_eq!(g, [0, 1, 2], "{p}");
    assert!(ids(&p).iter().all(|i| i.starts_with("tsk-")), "{p}");
    assert!(p["tasks"][0].get("assumptions").is_none(), "{p}");
    assert_eq!(
        p["tasks"][1]["assumptions"].as_array().unwrap().len(),
        1,
        "{p}"
    );
    // An id that names no earlier task is refused, by name.
    let o = r.run(
        &["plan", "--json"],
        r#"{"tasks":[{"id":"a","goal":"A","depends":["b"]},{"id":"b","goal":"B"}]}"#,
    );
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("task 0: depends on the id \"b\", which is not an earlier task"),
        "{err}"
    );
    let o = r.run(
        &["plan", "--json"],
        r#"{"tasks":[{"id":"a","goal":"A"},{"id":"a","goal":"B"}]}"#,
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("is already another task's"));
}

/// Records written after a task is done (a decision, a lesson) are
/// committed through verify, and nothing of the repo's runs for them.
#[test]
fn records_alone_are_committed_without_running_checks() {
    let r = Repo::new("records");
    let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    cfg.push_str("\n[verify]\ncommands = [\"test -f src/b.txt\"]\n");
    r.put("ktesio.toml", &cfg);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "commands"]);
    let p = r.plan(json!({"tasks": [{"goal": "Add b", "files": ["src/b.txt"]}]}));
    let t = &ids(&p)[0];
    r.put("src/b.txt", "two\n");
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(
        (v["ran"].as_array().unwrap().len(), &v["next"]),
        (1, &json!("done")),
        "{v}"
    );

    // On the done task: committed as a follow-up, with no command run. The
    // lesson is about the task's file, so it is the slice's (int-x69hgp#ac1).
    r.ok(
        &[
            "record",
            "lesson",
            "--title",
            "b needs a",
            "--path",
            "src/b.txt",
            "--json",
        ],
        "Seen once.",
    );
    let head = r.git(&["rev-parse", "HEAD"]);
    let peek = r.ok(&["verify", t, "--json"], "");
    assert_eq!(
        peek["sha"],
        head.trim(),
        "without --commit nothing happens: {peek}"
    );
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(
        (v["ran"].as_array().unwrap().len(), &v["outcome"]),
        (0, &json!(0)),
        "{v}"
    );
    let show = r.git(&["show", "--name-only", "--format=%s%n%b", "HEAD"]);
    // int-jvm7xw#ac4: named by the record, not by the task's goal again.
    assert!(show.starts_with("Record a lesson: b needs a\n"), "{show}");
    assert!(show.contains(&format!("Ktesio-Task: {t}")) && show.contains(".ktesio/lessons/"));
    assert!(r.committed().is_empty(), "records only: {show}");

    // With free text too.
    r.ok(
        &["record", "decision", "--title", "Keep b small", "--json"],
        "Why.",
    );
    let v = r.ok(
        &["verify", "Record why b stays small", "--commit", "--json"],
        "",
    );
    assert_eq!(v["ran"].as_array().unwrap().len(), 0, "{v}");
    assert!(v.get("flags").is_none(), "{v}");
    assert!(r.git(&["status", "--porcelain"]).is_empty());

    // Records are still not the work of a task that names other files.
    let p = r.plan(json!({"tasks": [{"goal": "Add c", "files": ["src/c.txt"]}]}));
    r.ok(
        &["record", "decision", "--title", "Use c", "--json"],
        "Because.",
    );
    let v = r.out(&["verify", &ids(&p)[0], "--commit", "--json"], "");
    assert!(v["failure"].as_str().unwrap().contains("no changes"), "{v}");
}

/// int-e4tm0h#ac1: names git would quote (spaces, non-ASCII) are told apart
/// the same way, and a file the plan names goes in even though it is old.
#[test]
fn untracked_names_with_spaces_and_accents_are_matched() {
    let r = Repo::new("untracked-names");
    r.put("old notes/café draft.md", "mine\n");
    r.put("-dash.md", "mine too\n");
    let p = r.plan(json!({"tasks": [{"goal": "Add b", "files": ["src/b file.txt"]}]}));
    r.put("src/b file.txt", "two\n");
    let v = r.ok(&["verify", &ids(&p)[0], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/b file.txt"], "{v}");
    let left = r.git(&["status", "--porcelain", "-z"]);
    assert!(
        left.contains("old notes/") && left.contains("-dash.md"),
        "{left}"
    );
    // Only the drafts are left, so the done task has nothing new.
    assert_eq!(
        r.ok(&["verify", &ids(&p)[0], "--commit", "--json"], "")["outcome"],
        0
    );
}

/// int-rjk94g#ac1: a call asked because more tasks build on it than its
/// leash allows says so once, on the card and in its `why`.
#[test]
fn card_gives_each_reason_once() {
    let r = Repo::new("card-once");
    let tasks: Vec<Value> = (0..5)
        .map(|i| json!({"goal": format!("Build part {i} of the importer"), "files": [format!("src/p{i}.rs")]}))
        .collect();
    let p = r.plan(json!({"tasks": tasks, "calls": [
        {"text": "Keep rows in arrival order", "confidence": 0.9, "recommend": "yes", "options": ["yes", "no"]}
    ]}));
    let card = p["card"].as_str().unwrap();
    assert_eq!(card.matches("tasks build on it").count(), 1, "{card}");
    assert!(
        card.contains("why it matters: 5 tasks build on it, more than its leash of 2\n"),
        "{card}"
    );
    assert_eq!(p["calls"][0]["why"].as_array().unwrap().len(), 1, "{p}");
}

/// int-rjk94g#ac2: a copy question is on the card however many costlier
/// asks there are, and the card names the questions it left out.
#[test]
fn card_keeps_required_asks_and_names_the_rest() {
    let r = Repo::new("card-must");
    let tasks = json!([
        {"goal": "Store the audit rows", "files": ["src/audit.rs"]},
        {"goal": "Show the audit rows", "files": ["src/view.rs"]}
    ]);
    let costly = |what: &str| json!({"text": format!("Which database table holds the {what} rows"), "confidence": 0.3, "recommend": "a new one"});
    let p = r.plan(json!({"tasks": tasks, "calls": [
        costly("audit"), costly("export"), costly("billing"), costly("session"),
        {"text": "Button label says Export", "confidence": 0.95, "recommend": "Export", "depends": [1]}
    ]}));
    let card = p["card"].as_str().unwrap();
    assert!(card.starts_with("Before I build ("), "{card}");
    assert!(card.contains(", 3 questions:\n"), "{card}");
    assert!(card.contains("Button label says Export"), "{card}");
    let ledger = p["ledger"].as_array().unwrap();
    assert_eq!(ledger.len(), 2, "{p}");
    assert!(
        card.contains("Not asked now, kept as open questions:\n"),
        "{card}"
    );
    for id in ledger {
        assert!(card.contains(id.as_str().unwrap()), "{card}");
    }
    assert!(p["calls"][4]["id"].is_null(), "no question record: {p}");

    // Required asks alone may pass the cap: none of them is dropped.
    let labels: Vec<Value> = ["Save", "Send", "Share", "Print"]
        .iter()
        .map(|l| json!({"text": format!("Button label says {l}"), "confidence": 0.9, "recommend": l}))
        .collect();
    let p = r.plan(json!({"tasks": [{"goal": "Add the toolbar buttons", "files": ["src/bar.rs"]}], "calls": labels}));
    let card = p["card"].as_str().unwrap();
    assert!(card.contains(", 4 questions:\n"), "{card}");
    assert!(p["ledger"].is_null(), "{p}");
}

/// int-rjk94g#ac3: a sweep over a folder is sized by the files that hold
/// its `match` text, an amend keeps that, and a folder without it is not
/// counted file by file.
#[test]
fn sizing_counts_the_files_that_hold_the_match() {
    let r = Repo::new("sizing");
    for i in 0..8 {
        let cite = if i < 2 { "// see HACR-6.7\n" } else { "" };
        r.put(
            &format!("src/m{i}.rs"),
            &format!("{cite}pub fn f{i}() {{}}\n"),
        );
    }
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "modules"]);
    let why = |p: &Value| p["tasks"][0]["why"].to_string();
    let sweep = json!({"goal": "Rewrite the HACR citations in comments to the new form",
        "files": ["src"], "match": "HACR-", "kind": "docs"});
    let p = r.plan(json!({"tasks": [sweep]}));
    assert!(
        why(&p).contains("sized by match: 2 of 8 files in scope hold it"),
        "{p}"
    );
    assert!(!why(&p).contains("large"), "{p}");
    assert_eq!(p["tasks"][0]["tier"], "fast", "{p}");

    let id = ids(&p)[0].clone();
    let p = r.plan(json!({"slice": p["slice"], "amend": true,
        "tasks": [{"id": id, "check": "true"}]}));
    assert!(why(&p).contains("sized by match: 2 of 8"), "{p}");

    let p = r.plan(
        json!({"tasks": [{"goal": "Tidy the modules under src one by one",
        "files": ["src"], "kind": "refactor"}]}),
    );
    assert!(
        why(&p).contains("8 files in the listed folders are not sized"),
        "{p}"
    );
    assert!(!why(&p).contains("large"), "{p}");
    assert_eq!(p["tasks"][0]["needs_triage"], true, "{p}");
}

/// int-czntxr#ac3: a check that does not parse is refused at plan time and
/// nothing is written.
#[test]
fn vet_refuses_a_check_that_does_not_parse() {
    let r = Repo::new("vet-parse");
    let o = r.run(
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Add b", "files": ["src/b.txt"], "check": "grep -q \"a src/a.txt"}]})
            .to_string(),
    );
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("task 0") && err.contains("does not parse"),
        "{err}"
    );
    let s = r.out(&["status", "--json"], "");
    assert!(!s.to_string().contains("slc-"), "{s}");
}

/// int-czntxr#ac2: a check that runs a script from outside the repo is refused.
#[test]
fn vet_refuses_a_script_outside_the_repo() {
    let r = Repo::new("vet-outside");
    let script = r.dir.join("home").join("check.sh");
    std::fs::write(&script, "true\n").unwrap();
    let o = r.run(
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Add b", "files": ["src/b.txt"], "check": format!("sh {}", script.display())}]})
            .to_string(),
    );
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("task 0") && err.contains("outside the repo"),
        "{err}"
    );
}

/// int-czntxr#ac3: a lost value only warns, once: a re-plan that leaves the
/// check alone says nothing, and a clean plan carries no `warn`.
#[test]
fn vet_warns_without_blocking() {
    let r = Repo::new("vet-warn");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "grep -rn foo . --exclude-dir="}
    ]}));
    assert_eq!(p["warn"].as_array().map(Vec::len), Some(1), "{p}");
    assert!(p["warn"][0].as_str().unwrap().starts_with("task 0:"), "{p}");
    let (slice, id) = (p["slice"].clone(), p["tasks"][0]["id"].clone());
    let again =
        r.plan(json!({"slice": slice, "amend": true, "tasks": [{"id": id, "goal": "Add b now"}]}));
    assert!(again.get("warn").is_none(), "{again}");
    let again = r.plan(json!({"slice": slice, "amend": true, "tasks": [{"id": id, "check": "grep -v \"\" src/b.txt"}]}));
    assert_eq!(again["warn"].as_array().map(Vec::len), Some(1), "{again}");
    let q = r.plan(json!({"tasks": [
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"}
    ]}));
    assert!(q.get("warn").is_none(), "{q}");
}

/// int-s55zrc#ac1: a title too long to fit is cut at a word instead of
/// refused, and what was cut opens the body.
#[test]
fn long_title_moves_into_the_body() {
    let r = Repo::new("title");
    let title = "Checks read each file once and keep what they found by content hash so a second look at the same tree costs nothing at all, even after a branch switch";
    let v = r.ok(&["record", "decision", "--title", title, "--json"], "Why.");
    let text = std::fs::read_to_string(r.root().join(v["path"].as_str().unwrap())).unwrap();
    let (front, body) = text.split_once("+++\n\n").unwrap();
    let head = front.split("title = \"").nth(1).unwrap();
    let head = &head[..head.find('"').unwrap()];
    let (rest, why) = body.split_once("\n\n").unwrap();
    assert!(head.len() <= 120 && head.len() > 100, "{text}");
    assert_eq!(
        format!(
            "{} {}",
            head.strip_suffix("...").unwrap(),
            rest.strip_prefix("...").unwrap()
        ),
        title,
        "{text}"
    );
    assert_eq!(
        (v["moved"].as_u64().unwrap() as usize, why),
        (rest.len(), "Why.\n")
    );
    // The same long title again is still the same record.
    let again = r.ok(&["record", "decision", "--title", title, "--json"], "Why.");
    assert_eq!((&again["id"], &again["existing"]), (&v["id"], &json!(true)));
    // Another long title with the same start is another record.
    let other = format!("{} or a rebase", title);
    let v2 = r.ok(&["record", "decision", "--title", &other, "--json"], "Why.");
    assert!(v2["id"] != v["id"] && v2.get("existing").is_none(), "{v2}");
    // A title that fits says nothing about moving.
    let v = r.ok(
        &["record", "decision", "--title", "Short", "--json"],
        "Why.",
    );
    assert!(v.get("moved").is_none(), "{v}");
}

/// A branch `side` that changes `src/a.txt`, adds `src/s.txt` and deletes
/// `src/d.txt`, and a main line that changes both its own way: merging
/// `side` conflicts on the two, and is left in progress.
fn diverged(name: &str) -> Repo {
    let r = Repo::new(name);
    r.put("src/d.txt", "old\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "d"]);
    r.git(&["checkout", "-qb", "side"]);
    r.put("src/a.txt", "side\n");
    r.put("src/s.txt", "new\n");
    r.git(&["rm", "-q", "src/d.txt"]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side work"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/a.txt", "main\n");
    r.put("src/d.txt", "changed\n");
    r.git(&["commit", "-qam", "main work"]);
    let _ = Command::new("git")
        .args(["merge", "-q", "--no-commit", "side"])
        .current_dir(r.root())
        .output()
        .unwrap();
    r
}

/// int-s55zrc#ac2: verify concludes a merge in progress as a merge, once
/// its conflicts are resolved and the merged tree passes.
#[test]
fn merge_in_progress_is_concluded_by_verify() {
    let r = diverged("merge");
    r.put("draft.txt", "mine\n");
    // Markers still in a conflicted file: nothing is committed.
    let v = r.out(&["verify", "merge side", "--commit", "--json"], "");
    assert_eq!((&v["pass"], &v["next"]), (&json!(false), &json!("retry")));
    assert!(v["failure"].as_str().unwrap().contains("src/a.txt"), "{v}");
    assert!(r.root().join(".git/MERGE_HEAD").exists());

    r.put("src/a.txt", "main and side\n");
    // A file one side deleted has no markers to remove: it needs a choice.
    let v = r.out(&["verify", "merge side", "--commit", "--json"], "");
    let why = v["failure"].as_str().unwrap();
    assert!(
        why.contains("src/d.txt") && !why.contains("src/a.txt"),
        "{v}"
    );
    r.git(&["rm", "-q", "src/d.txt"]);
    // Without commit it only checks.
    let v = r.ok(&["verify", "merge side", "--json"], "");
    assert!(v["flags"].to_string().contains("merge in progress"), "{v}");
    let v = r.ok(&["verify", "merge side", "--commit", "--json"], "");
    assert_eq!(
        (&v["pass"], &v["outcome"]),
        (&json!(true), &json!(0)),
        "{v}"
    );
    assert!(v["flags"].to_string().contains("merge concluded"), "{v}");
    let show = r.git(&["log", "-1", "--format=%P%n%B"]);
    let (parents, msg) = show.split_once('\n').unwrap();
    assert_eq!(parents.split(' ').count(), 2, "{show}");
    assert!(msg.starts_with("Merge branch 'side'"), "{show}");
    assert!(!msg.contains("Ktesio-") && !msg.contains('#'), "{show}");
    // The resolution and the other branch's file are in; the draft is not.
    assert_eq!(r.git(&["show", "HEAD:src/a.txt"]), "main and side\n");
    assert_eq!(r.git(&["status", "--porcelain"]), "?? draft.txt\n");
    assert!(!r.root().join(".git/MERGE_HEAD").exists());

    // A merge with nothing to resolve brings nothing to review.
    r.git(&["checkout", "-qb", "more"]);
    r.put("src/m.txt", "more\n");
    r.git(&["add", "src/m.txt"]);
    r.git(&["commit", "-qm", "more work"]);
    r.git(&["checkout", "-q", "-"]);
    r.git(&["merge", "-q", "--no-ff", "--no-commit", "more"]);
    let v = r.ok(&["verify", "merge more", "--commit", "--json"], "");
    assert!(v["review"]["lenses"].as_array().unwrap().is_empty(), "{v}");
    assert!(
        r.git(&["log", "-1", "--format=%s"])
            .starts_with("Merge branch 'more'")
    );
}

/// int-s55zrc#ac2: a merge is nobody's task. On a done task it is not
/// counted; an unfinished task waits until the merge is concluded.
#[test]
fn merge_is_never_a_tasks_work() {
    let r = diverged("mergetask");
    r.git(&["merge", "--abort"]);
    let p = r.plan(json!({"tasks": [
        {"id": "b", "goal": "Add b", "files": ["src/b.txt"]},
        {"id": "c", "goal": "Add c", "files": ["src/c.txt"]},
    ]}));
    let t = ids(&p);
    r.put("src/b.txt", "two\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    let _ = Command::new("git")
        .args(["merge", "-q", "--no-commit", "side"])
        .current_dir(r.root())
        .output()
        .unwrap();
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/d.txt"]);

    let o = r.run(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("merge is in progress"), "{err}");

    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["outcome"], 0, "{v}");
    // The file resolved here is up for review.
    assert!(!v["review"]["lenses"].as_array().unwrap().is_empty(), "{v}");
    let show = r.git(&["log", "-1", "--format=%P%n%B"]);
    assert!(show.contains("Merge branch 'side'") && !show.contains("Ktesio-Task"));
    assert_eq!(
        statuses(&r, p["slice"].as_str().unwrap())
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>(),
        ["done", "planned"]
    );
}

/// int-s55zrc#ac3: the ktb-build skill names the merge steps: merge without
/// committing, resolve, then verify the merge, in that order.
#[test]
fn build_skill_names_the_merge_steps() {
    let skill = ktesio_hosts::SKILLS
        .iter()
        .find(|(k, _)| *k == "ktb-build")
        .map(|(_, b)| *b)
        .unwrap();
    let merge = skill.find("`git merge --no-commit BRANCH`");
    let verify = skill.find("`verify {task: \"merge\", commit: true}`");
    assert!(merge.is_some(), "skill lacks the git merge step");
    assert!(verify.is_some(), "skill lacks the verify merge step");
    let (merge, verify) = (merge.unwrap(), verify.unwrap());
    assert!(merge < verify, "the merge step must come before verify");
    assert!(
        skill[merge..verify].contains("resolve conflicts"),
        "skill lacks the resolve step between merge and verify"
    );
}
