//! verify, check and digest through the CLI: free-text work, failures that
//! retry, escalate or stop, acceptance checks, controls, review lenses,
//! `[verify]` rules, leashes, settling assumptions, drift and the digest.

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with Ktesio Build initialised and nothing committed.
    fn empty(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-vpaths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // Off the network: no sync fetches the embedding model.
        let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
        cfg.push_str("\n[index]\nmodel = \"off\"\n");
        r.put("ktesio.toml", &cfg);
        r.put("src/a.txt", "one\n");
        r
    }
    /// The same, with one commit.
    fn new(name: &str) -> Repo {
        let r = Repo::empty(name);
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
    fn rm(&self, rel: &str) {
        let p = self.root().join(rel);
        if p.is_dir() {
            std::fs::remove_dir_all(p).unwrap();
        } else {
            std::fs::remove_file(p).unwrap();
        }
    }
    /// Append to ktesio.toml and commit it.
    fn config(&self, extra: &str) {
        let mut cfg = std::fs::read_to_string(self.root().join("ktesio.toml")).unwrap();
        cfg.push_str(extra);
        self.put("ktesio.toml", &cfg);
        self.git(&["add", "ktesio.toml"]);
        self.git(&["commit", "-qm", "config"]);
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
        // `<dir>/bin` first: stand-in tools a test writes there win.
        let path = format!(
            "{}:{}:{}",
            self.dir.join("bin").display(),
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
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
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
    /// Run, require exit `code`, return stderr.
    fn fails(&self, args: &[&str], code: i32) -> String {
        let o = self.run(args, "");
        assert_eq!(
            o.status.code(),
            Some(code),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// Write a record; its id.
    fn record(&self, kind: &str, title: &str, extra: &[&str], body: &str) -> String {
        let mut args = vec!["record", kind, "--title", title];
        args.extend(extra);
        args.push("--json");
        self.ok(&args, body)["id"].as_str().unwrap().to_string()
    }
    fn verify(&self, args: &[&str]) -> Value {
        let mut v = vec!["verify"];
        v.extend(args);
        v.push("--json");
        self.out(&v, "")
    }
    /// Files in HEAD's commit outside `.ktesio/`.
    fn committed(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .filter(|l| !l.starts_with(".ktesio/"))
            .map(str::to_string)
            .collect()
    }
    fn body(&self) -> String {
        self.git(&["log", "-1", "--format=%B"])
    }
    fn commits(&self) -> usize {
        self.git(&["rev-list", "--count", "HEAD"])
            .trim()
            .parse()
            .unwrap()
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

fn lenses(v: &Value) -> Vec<String> {
    v["review"]["lenses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_string())
        .collect()
}

fn has_flag(v: &Value, part: &str) -> bool {
    v["flags"]
        .as_array()
        .is_some_and(|f| f.iter().any(|x| x.as_str().unwrap().contains(part)))
}

fn findings<'a>(v: &'a Value, kind: &str) -> Vec<&'a Value> {
    v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == kind)
        .collect()
}

/// Free-text verify: an unknown id is refused, an unplanned commit with
/// many untracked files stops and lists some, and `--tracked` commits only
/// what is staged, naming what it left out.
#[test]
fn free_text_verify_commits_only_what_is_tracked() {
    let r = Repo::new("free");
    let err = r.fails(&["verify", "tsk-zzzzzz", "--json"], 2);
    assert!(err.contains("unknown task tsk-zzzzzz"), "{err}");

    let v = r.verify(&["Tidy the notes"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(has_flag(&v, "no test, type or lint command found"), "{v}");

    for i in 0..10 {
        r.put(&format!("notes/n{i}.md"), "mine\n");
    }
    let before = r.commits();
    let err = r.fails(&["verify", "Add the notes", "--commit", "--json"], 2);
    assert!(
        err.contains("10 untracked file(s)") && err.contains("(+2 more)"),
        "{err}"
    );
    assert_eq!(r.commits(), before);

    r.put("src/keep.txt", "keep\n");
    r.git(&["add", "src/keep.txt"]);
    let v = r.verify(&["Add keep", "--commit", "--tracked", "--tokens", "500"]);
    assert_eq!(
        (&v["pass"], &v["next"]),
        (&json!(true), &json!("done")),
        "{v}"
    );
    assert_eq!(r.commits(), before + 1);
    assert_eq!(r.committed(), ["src/keep.txt"], "{v}");
    assert!(has_flag(&v, "10 untracked file(s) (--tracked)"), "{v}");
    assert!(has_flag(&v, "(+5 more)"), "{v}");
    // int-p040h9#ac1: free text has no task id, so no empty trailer.
    assert!(!r.body().contains("Ktesio-Task:"), "{}", r.body());

    let err = r.fails(&["verify", "Add more", "--tokens", "many", "--json"], 2);
    assert!(err.contains("--tokens takes a number"), "{err}");
}

/// A repo with no commit yet: verify commits everything staged as the
/// first commit.
#[test]
fn first_commit_of_a_repo_without_history() {
    let r = Repo::empty("first");
    r.git(&["add", "-A"]);
    let v = r.verify(&["Start the app", "--commit"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(!v["sha"].as_str().unwrap().is_empty(), "{v}");
    assert_eq!(r.commits(), 1);
    let files = r.committed();
    assert!(
        files.contains(&"src/a.txt".to_string()) && files.contains(&"ktesio.toml".to_string()),
        "{files:?}"
    );
}

/// A failing check retries, then escalates one tier, then stops; a task
/// already at the top tier stops on its second failure; a missing tool
/// stops at once. The digest groups those failures and costs them.
#[test]
fn failures_retry_escalate_and_stop_and_the_digest_learns_from_them() {
    let r = Repo::new("outcomes");
    let p = r.plan(json!({"tokens": 1000, "tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "echo boom-line; exit 1"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "false", "kind": "chore"},
        {"goal": "Add d", "files": ["src/d.txt"], "check": "ktb_no_such_tool_xyz --check"}
    ], "triage": [{"task": 1, "tier": "deep"}]}));
    let t = ids(&p);
    assert_eq!(p["tasks"][1]["tier"], "deep", "{p}");
    let first_tier = p["tasks"][0]["tier"].as_str().unwrap().to_string();
    assert_ne!(first_tier, "deep", "{p}");
    for f in ["src/b.txt", "src/c.txt", "src/d.txt"] {
        r.put(f, "x\n");
    }

    let a1 = r.verify(&[&t[0], "--tokens", "1234"]);
    assert_eq!((&a1["pass"], &a1["next"]), (&json!(false), &json!("retry")));
    assert!(a1.get("tier").is_none(), "{a1}");
    assert!(
        a1["failure"].as_str().unwrap().contains("boom-line"),
        "{a1}"
    );
    let a2 = r.verify(&[&t[0]]);
    assert_eq!(a2["next"], "escalate", "{a2}");
    let up = a2["tier"].as_str().unwrap();
    assert_ne!(up, first_tier, "{a2}");
    let a3 = r.verify(&[&t[0]]);
    assert_eq!(a3["next"], "stop", "{a3}");

    let b1 = r.verify(&[&t[1]]);
    assert_eq!(b1["next"], "retry", "{b1}");
    let b2 = r.verify(&[&t[1]]);
    assert_eq!(b2["next"], "stop", "nothing above deep: {b2}");
    assert!(b2.get("tier").is_none(), "{b2}");

    let o = r.run(&["verify", &t[2], "--json"], "");
    assert_eq!(o.status.code(), Some(1));
    let c1: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(c1["next"], "stop", "{c1}");
    let f = c1["failure"].as_str().unwrap();
    assert!(
        f.starts_with("stopped: `ktb_no_such_tool_xyz` is not installed"),
        "{f}"
    );

    let d = r.ok(&["digest", "--since", "2000-01-01", "--peek", "--json"], "");
    let learn = d["learn"].as_array().unwrap();
    let boom = learn
        .iter()
        .find(|l| l["failure"] == "boom-line" && l["tier"] == first_tier.as_str())
        .unwrap_or_else(|| panic!("{d}"));
    assert_eq!(
        (&boom["times"], &boom["tasks"]),
        (&json!(2), &json!([t[0]]))
    );
    assert!(
        learn
            .iter()
            .any(|l| l["tier"] == "deep" && l["tasks"] == json!([t[1]])),
        "{d}"
    );
    let cost = d["cost"].as_array().unwrap();
    let tasks: i64 = cost.iter().map(|c| c["tasks"].as_i64().unwrap()).sum();
    assert_eq!(tasks, 6, "one row per attempt: {d}");
    let deep = cost.iter().find(|c| c["tier"] == "deep").unwrap();
    assert_eq!(deep["first_try"], 0, "{d}");
    assert!(
        deep["tokens"].as_i64().unwrap() >= 120_000,
        "estimated: {d}"
    );
    assert_eq!(d["estimated"], true, "{d}");
    assert!(d["planning_share"].as_f64().unwrap() > 0.0, "{d}");
    let text = d["text"].as_str().unwrap();
    assert!(text.contains("**To learn from** · "), "{text}");
    assert!(text.contains("boom-line"), "{text}");
    assert!(text.contains("**Cost** · "), "{text}");
    assert!(
        text.lines()
            .any(|l| l.starts_with("| deep ") && l.contains("| all ")),
        "{text}"
    );
    assert!(
        text.contains(
            "\nEstimated: the tier's default figure, for tasks with no count reported.\n"
        ),
        "{text}"
    );
    assert!(text.contains("; planning "), "{text}");
    assert!(text.contains(". Run the `ktb-learn` skill: "), "{text}");
}

/// The digest lists commits with trailers (ten, then a count), open
/// questions and drift, parses `--since`, and `--peek` leaves its mark.
#[test]
fn digest_lists_built_work_questions_and_drift() {
    let r = Repo::new("digest");
    let q = r.record("question", "Which page size do phones get?", &[], "Open.");
    for i in 0..11 {
        r.git(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            &format!("Work {i}\n\nKtesio-Task: tsk-wrkr{i:02}\nKtesio-Assumption: asm-test{i:02}"),
        ]);
    }
    r.put(".ktesio/decisions/dec-broken.md", "not a record\n");

    let d = r.ok(&["digest", "--since", "946684800", "--peek", "--json"], "");
    let built = d["built"].as_array().unwrap();
    assert_eq!(built.len(), 11, "{d}");
    assert_eq!(built[0]["task"], "tsk-wrkr10", "{d}");
    assert_eq!(built[0]["assumptions"], json!(["asm-test10"]), "{d}");
    assert_eq!(
        d["questions"],
        json!([[q, "Which page size do phones get?"]]),
        "{d}"
    );
    assert!(
        d["drift"].to_string().contains("dec-broken.md"),
        "invalid file is drift: {d}"
    );
    let text = d["text"].as_str().unwrap();
    assert!(
        text.starts_with("**Built** · 11 commits since 2000-01-01\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "\n… 1 more: `git log --oneline -F --grep=Ktesio-Task: --since='@946684800 +0000'`\n"
        ),
        "{text}"
    );
    assert!(text.contains("**Drift** · 1 finding to fix\n"), "{text}");
    assert!(
        text.contains("**Open questions** · 1 waiting for an answer\n")
            && text.contains(&format!("| `{q}` | Which page size")),
        "{text}"
    );

    let err = r.fails(&["digest", "--since", "soon", "--json"], 2);
    assert!(err.contains("is not unix seconds or YYYY-MM-DD"), "{err}");
    let d = r.ok(&["digest", "--since", "2026-01-01", "--peek", "--json"], "");
    assert_eq!(d["since"], 1_767_225_600, "{d}");

    // Peek twice: both a week back. A real digest moves the mark to now.
    let s1 = r.ok(&["digest", "--peek", "--json"], "")["since"]
        .as_i64()
        .unwrap();
    let s2 = r.ok(&["digest", "--json"], "")["since"].as_i64().unwrap();
    assert!(s2 >= s1 && s2 - s1 < 60, "{s1} {s2}");
    let s3 = r.ok(&["digest", "--peek", "--json"], "")["since"]
        .as_i64()
        .unwrap();
    assert!(s3 - s2 >= 6 * 86_400, "mark moved: {s2} {s3}");
}

/// An assumption whose leash is used pauses the next task built on it;
/// check and digest show it; reject with --revert undoes the commits built
/// on it and keeps the records; the paused task then goes on.
#[test]
fn spent_leash_pauses_until_the_assumption_is_rejected() {
    let r = Repo::new("leash");
    let asm = r.record(
        "assumption",
        "Rows keep arrival order",
        &["--confidence", "0.9", "--leash", "1"],
        "Assumed.",
    );
    let other = r.record(
        "assumption",
        "Pages hold fifty rows",
        &["--confidence", "0.8", "--leash", "3"],
        "Assumed.",
    );
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"]},
        {"goal": "Add c", "files": ["src/c.txt"]}
    ], "calls": [
        {"text": "Keep rows in arrival order", "confidence": 0.9, "recommend": "Rows keep arrival order"}
    ]}));
    let t = ids(&p);
    assert_eq!(p["tasks"][1]["assumptions"], json!([asm]), "{p}");

    r.put("src/b.txt", "two\n");
    let v = r.verify(&[&t[0], "--commit"]);
    assert_eq!(v["next"], "done", "{v}");
    let sha = v["sha"].as_str().unwrap().to_string();
    let body = r.body();
    for want in [
        format!("Ktesio-Task: {}", t[0]),
        format!("Ktesio-Slice: {}", p["slice"].as_str().unwrap()),
        format!("Ktesio-Assumption: {asm}"),
    ] {
        assert!(body.contains(&want), "{want}: {body}");
    }

    r.put("src/c.txt", "three\n");
    let o = r.run(&["verify", &t[1], "--json"], "");
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["next"], "pause", "{v}");
    assert!(
        v["failure"].as_str().unwrap().contains(&format!(
            "assumption {asm} (Rows keep arrival order) has used its leash of 1"
        )),
        "{v}"
    );
    assert!(v["ran"].as_array().unwrap().is_empty(), "nothing ran: {v}");

    let c = r.out(&["check", "--json"], "");
    let leash = findings(&c, "leash");
    assert_eq!(leash.len(), 1, "{c}");
    assert_eq!(leash[0]["id"], asm.as_str());
    assert_eq!(leash[0]["severity"], "warn");

    let d = r.ok(&["digest", "--peek", "--json"], "");
    let w = d["waiting"].as_array().unwrap();
    assert_eq!(w.len(), 2, "{d}");
    assert_eq!(
        (&w[0]["id"], &w[0]["used"], &w[0]["leash"], &w[0]["commits"]),
        (&json!(asm), &json!(1), &json!(1), &json!(1)),
        "fullest leash first: {d}"
    );
    assert_eq!(w[1]["id"], other.as_str(), "{d}");
    let text = d["text"].as_str().unwrap();
    assert!(
        text.contains("**Assumptions** · 2 to settle: accept or reject each\n"),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "1. Settle `{asm}`: its leash is spent (1/1), so tasks built on it pause."
        )),
        "{text}"
    );
    assert!(
        !d["drift"].to_string().contains("leash"),
        "leashes are not drift: {d}"
    );

    // A dirty tree is never reverted over.
    r.put("src/a.txt", "dirty\n");
    let err = r.fails(&["reject", &asm, "--revert", "--json"], 2);
    assert!(err.contains("the working tree has changes"), "{err}");
    r.git(&["checkout", "--", "src/a.txt"]);

    let before = r.commits();
    let s = r.ok(
        &[
            "reject",
            &asm,
            "--revert",
            "--note",
            "Order is by id",
            "--json",
        ],
        "",
    );
    assert_eq!(
        (&s["reverted"], &s["commits"]),
        (&json!(true), &json!([sha])),
        "{s}"
    );
    let dec = s["id"].as_str().unwrap();
    assert!(dec.starts_with("dec-"), "{s}");
    assert_eq!(r.commits(), before + 1);
    assert!(!r.root().join("src/b.txt").exists(), "the code is reverted");
    let body = r.body();
    assert!(
        body.contains(&format!("Ktesio-Rejected: {asm}"))
            && body.contains(&format!("Ktesio-Decision: {dec}")),
        "{body}"
    );
    let text = std::fs::read_to_string(r.root().join(s["path"].as_str().unwrap())).unwrap();
    assert!(
        text.contains("Rejected: Rows keep arrival order") && text.contains("Order is by id"),
        "{text}"
    );
    let rec = format!(".ktesio/assumptions/{asm}.md");
    assert!(r.root().join(&rec).is_file(), "records survive the revert");
    assert!(
        r.git(&["show", "--name-only", "--format=", "HEAD"])
            .contains(&format!("{dec}.md")),
        "the decision is in the revert commit"
    );

    let err = r.fails(&["reject", &asm, "--json"], 2);
    assert!(
        err.contains(&format!("{asm} is already settled by {dec}")),
        "{err}"
    );
    let d = r.ok(&["digest", "--peek", "--json"], "");
    assert!(d["wasted_share"].as_f64().unwrap() > 0.0, "{d}");

    // Settled, it no longer holds the task back.
    let v = r.verify(&[&t[1]]);
    assert_eq!(
        (&v["pass"], &v["next"]),
        (&json!(true), &json!("done")),
        "{v}"
    );
}

/// accept writes a decision that supersedes the assumption; reject without
/// --revert only lists; ids that are not open assumptions are refused.
#[test]
fn accept_and_reject_settle_assumptions() {
    let r = Repo::new("settle");
    let a = r.record(
        "assumption",
        "Timestamps are UTC",
        &["--confidence", "0.8", "--leash", "2", "--path", "src"],
        "Assumed.",
    );
    let b = r.record(
        "assumption",
        "Exports are CSV",
        &["--confidence", "0.8", "--leash", "2"],
        "Assumed.",
    );
    let s = r.ok(&["accept", &a, "--note", "Confirmed by ops", "--json"], "");
    let dec = s["id"].as_str().unwrap().to_string();
    assert_eq!(s["commits"], json!([]), "{s}");
    assert!(s.get("reverted").is_none(), "{s}");
    let text = std::fs::read_to_string(r.root().join(s["path"].as_str().unwrap())).unwrap();
    assert!(
        text.contains("title = \"Timestamps are UTC\"")
            && text.contains(&format!("supersedes = [\"{a}\"]"))
            && text.contains("Confirmed by ops"),
        "{text}"
    );

    let s = r.ok(&["reject", &b, "--revert", "--json"], "");
    assert_eq!(s["commits"], json!([]), "{s}");
    assert!(s.get("reverted").is_none(), "nothing to revert: {s}");
    let text = std::fs::read_to_string(r.root().join(s["path"].as_str().unwrap())).unwrap();
    assert!(text.contains("Rejected: Exports are CSV"), "{text}");

    let err = r.fails(&["accept", &dec, "--json"], 2);
    assert!(
        err.contains(&format!("{dec} is not an assumption")),
        "{err}"
    );
    let err = r.fails(&["accept", "asm-zzzzzz", "--json"], 2);
    assert!(err.contains("unknown assumption asm-zzzzzz"), "{err}");
    let err = r.fails(&["accept", &a, "--json"], 2);
    assert!(err.contains("is already settled by"), "{err}");
    let d = r.ok(&["digest", "--peek", "--json"], "");
    assert_eq!(d["waiting"], json!([]), "settled: {d}");
}

/// dec-11395z: a task's acceptance checks must be
/// cited by a test, except a docs task's, whose commit claims them with
/// `Ktesio-Checks:`. An intent's tracker ref becomes a trailer when asked.
#[test]
fn acceptance_checks_need_a_citing_test_unless_docs_claim_them() {
    let r = Repo::new("acs");
    r.config("\n[trackers]\ntrailers = true\n");
    let intent = r.record(
        "intent",
        "Rows load and are noted",
        &["--ref", "ABC-12"],
        "Rows round-trip.\n\nac1: rows load\nac2: the changelog says so\n",
    );
    let p = r.plan(json!({"intent": intent, "tasks": [
        {"goal": "Load rows", "files": ["src/load.txt", "tests/load.txt"], "acs": ["ac1"]},
        {"goal": "Note row loading in the changelog", "kind": "docs",
         "files": ["CHANGELOG.md"], "acs": [format!("{intent}#ac2")]}
    ]}));
    let t = ids(&p);
    let slice = p["slice"].as_str().unwrap();

    r.put("src/load.txt", "rows\n");
    let before = r.commits();
    let v = r.verify(&[&t[0], "--commit"]);
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["failure"].as_str().unwrap().contains(&format!(
            "acceptance checks with no test referencing them: {intent}#ac1"
        )),
        "{v}"
    );
    assert_eq!(r.commits(), before, "nothing committed");

    r.put("tests/load.txt", &format!("covers {intent}#ac1\n"));
    let v = r.verify(&[&t[0], "--commit"]);
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/load.txt", "tests/load.txt"]);
    let body = r.body();
    for want in [
        format!("Ktesio-Task: {}", t[0]),
        format!("Ktesio-Slice: {slice}"),
        format!("Ktesio-Intent: {intent}"),
        "Refs ABC-12".to_string(),
    ] {
        assert!(body.contains(&want), "{want}: {body}");
    }
    assert!(!body.contains("Ktesio-Checks:"), "{body}");

    r.put("CHANGELOG.md", "- rows load\n");
    let v = r.verify(&[&t[1], "--commit"]);
    assert_eq!(v["next"], "done", "no test needed: {v}");
    assert_eq!(r.committed(), ["CHANGELOG.md"]);
    let body = r.body();
    assert!(
        body.contains(&format!("Ktesio-Checks: {intent}#ac2"))
            && body.contains(&format!("Ktesio-Task: {}", t[1]))
            && body.contains(&format!("Ktesio-Intent: {intent}")),
        "{body}"
    );
}

/// int-7j94kj#ac7: a test citing only `#ac10` doesn't cite `ac1`, even
/// when git config colours grep's output.
#[test]
fn a_citation_of_ac10_leaves_ac1_uncited_under_colour() {
    let r = Repo::new("ac10");
    r.git(&["config", "color.ui", "always"]);
    let intent = r.record(
        "intent",
        "Rows load",
        &[],
        "Rows load.\n\nac1: rows load\nac10: rows sort\n",
    );
    let p = r.plan(json!({"intent": intent, "tasks": [
        {"goal": "Load rows", "files": ["src/load.txt", "tests/load.txt"], "acs": ["ac1"]}
    ]}));
    let t = ids(&p);
    r.put("src/load.txt", "rows\n");
    r.put("tests/load.txt", &format!("covers {intent}#ac10\n"));
    let v = r.verify(&[&t[0]]);
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["failure"].as_str().unwrap().contains(&format!(
            "acceptance checks with no test referencing them: {intent}#ac1"
        )),
        "{v}"
    );
}

/// Controls run when their paths match: an error control fails verify, a
/// warn control only flags, one for other paths is skipped, and passing
/// commands are cached for the same tree.
#[test]
fn controls_fail_warn_or_skip_by_path() {
    let r = Repo::new("controls");
    r.config("\n[verify]\ndetect = false\ncommands = [\"test -f src/a.txt\"]\n");
    let err_ctl = r.record(
        "control",
        "Ok file exists",
        &["--check", "test -f src/ok.txt", "--severity", "error"],
        "Why.",
    );
    let warn_ctl = r.record(
        "control",
        "Lint is clean",
        &[
            "--check",
            "echo lint-noise; exit 1",
            "--severity",
            "warn",
            "--path",
            "src",
        ],
        "Why.",
    );
    r.record(
        "control",
        "Docs build",
        &["--check", "exit 7", "--severity", "error", "--path", "docs"],
        "Why.",
    );
    r.put("src/b.txt", "two\n");
    let o = r.run(&["verify", "Add b", "--json"], "");
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let f = v["failure"].as_str().unwrap();
    assert!(
        f.contains(&format!("control {err_ctl} (Ok file exists) failed")),
        "{v}"
    );
    assert!(!f.contains("exit 7"), "{v}");

    r.put("src/ok.txt", "ok\n");
    let v = r.verify(&["Add b"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(
        has_flag(
            &v,
            &format!("control {warn_ctl} (Lint is clean) failed (warn)")
        ),
        "{v}"
    );
    let cmds = v["ran"].to_string();
    assert!(!cmds.contains("exit 7"), "docs control skipped: {v}");

    let v = r.verify(&["Add b"]);
    let ran = v["ran"].as_array().unwrap();
    let cached = |cmd: &str| {
        ran.iter()
            .find(|x| x["cmd"] == cmd)
            .map(|x| x["cached"] == true)
    };
    assert_eq!(cached("test -f src/a.txt"), Some(true), "{v}");
    assert_eq!(cached("test -f src/ok.txt"), Some(true), "{v}");
    assert_eq!(
        cached("echo lint-noise; exit 1"),
        Some(false),
        "a failed warn control runs again: {v}"
    );
}

/// The review lenses follow what changed: UI files raise ux and copy,
/// manifests and auth code raise security, a record's risk tag makes the
/// review the task's, a hot path adds performance, and a contract flags.
#[test]
fn review_lenses_follow_the_kind_of_file() {
    let r = Repo::new("lenses");
    r.config("\n[verify]\ndetect = false\n");

    r.put("src/App.tsx", "export const App = 1;\n");
    let v = r.verify(&["Add the app"]);
    let l = lenses(&v);
    assert!(
        l.contains(&"ux".into()) && l.contains(&"copy".into()) && !l.contains(&"security".into()),
        "{v}"
    );
    assert_eq!(v["review"]["when"], "slice", "{v}");
    assert!(has_flag(&v, "file extension (src/App.tsx)"), "{v}");
    r.rm("src/App.tsx");

    r.put("package.json", "{}\n");
    let v = r.verify(&["Add the manifest"]);
    let l = lenses(&v);
    assert!(
        l.contains(&"security".into()) && !l.contains(&"ux".into()),
        "{v}"
    );
    r.rm("package.json");

    r.put("src/auth/login.txt", "x\n");
    let v = r.verify(&["Add login"]);
    assert!(lenses(&v).contains(&"security".into()), "{v}");
    r.rm("src/auth");

    r.put("src/plain.txt", "x\n");
    let v = r.verify(&["Add plain"]);
    assert_eq!(
        lenses(&v),
        ["correctness", "adversarial", "consistency"],
        "{v}"
    );
    r.rm("src/plain.txt");

    r.record(
        "decision",
        "Payments are hot",
        &["--tag", "hot", "--tag", "money", "--path", "src/pay.txt"],
        "Why.",
    );
    let contract = r.record(
        "contract",
        "The API returns rows",
        &["--path", "src/api.txt"],
        "Shape.",
    );
    r.put("src/pay.txt", "x\n");
    r.put("src/api.txt", "x\n");
    let v = r.verify(&["Add pay"]);
    let l = lenses(&v);
    assert!(
        l.contains(&"performance".into()) && l.contains(&"security".into()),
        "{v}"
    );
    assert_eq!(v["review"]["when"], "task", "{v}");
    assert!(
        has_flag(
            &v,
            &format!("contract {contract} (The API returns rows) covers changed code")
        ),
        "{v}"
    );
}

/// `[verify]` rules: a required level runs its command, a level with no
/// command fails, and a coverage floor passes, fails, or fails when the
/// command prints no percentage.
#[test]
fn path_rules_add_levels_and_coverage_floors() {
    let r = Repo::new("rules");
    r.config(
        r#"
[verify]
detect = false

[[verify.rules]]
path = "src"
require = ["unit"]
levels = { unit = "test -f src/a.txt" }

[[verify.rules]]
path = "lib"
require = ["e2e"]

[[verify.rules]]
path = "cov/hi"
coverage = 80.0
coverage_cmd = "echo 'lines 85.5%'"

[[verify.rules]]
path = "cov/lo"
coverage = 80.0
coverage_cmd = "echo 'lines 42.0%'"

[[verify.rules]]
path = "cov/none"
coverage = 80.0
coverage_cmd = "echo no number"

[[verify.rules]]
path = "cov/nocmd"
coverage = 80.0
"#,
    );
    let cmds = |v: &Value| -> Vec<String> {
        v["ran"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["cmd"].as_str().unwrap().to_string())
            .collect()
    };

    r.put("src/b.txt", "x\n");
    let v = r.verify(&["Add b"]);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(cmds(&v), ["test -f src/a.txt"], "{v}");
    r.rm("src/b.txt");

    r.put("lib/x.txt", "x\n");
    let v = r.verify(&["Add lib"]);
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(
        v["failure"], "lib: level \"e2e\" is required but has no command in [verify.rules] levels",
        "{v}"
    );
    assert!(cmds(&v).is_empty(), "nothing ran: {v}");
    r.rm("lib");

    r.put("cov/hi/x.txt", "x\n");
    let v = r.verify(&["Add hi"]);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(cmds(&v), ["echo 'lines 85.5%'"], "{v}");
    r.rm("cov/hi");

    r.put("cov/lo/x.txt", "x\n");
    let v = r.verify(&["Add lo"]);
    assert_eq!(
        v["failure"], "cov/lo: coverage 42.0% is under the 80.0% floor",
        "{v}"
    );
    r.rm("cov/lo");

    r.put("cov/none/x.txt", "x\n");
    let v = r.verify(&["Add none"]);
    assert_eq!(
        v["failure"], "cov/none: coverage command printed no percentage",
        "{v}"
    );
    r.rm("cov/none");

    r.put("cov/nocmd/x.txt", "x\n");
    let v = r.verify(&["Add nocmd"]);
    assert_eq!(
        v["pass"], true,
        "a floor without a command is not checked: {v}"
    );
    assert!(cmds(&v).is_empty(), "{v}");
}

/// check finds invalid files, broken links, contradictions on a subject
/// (not when one decision builds on the other), records dropped at their
/// source, stale records, and with --all paths that match no file.
#[test]
fn check_reports_each_kind_of_drift() {
    let r = Repo::new("check");
    let c = r.ok(&["check", "--json"], "");
    assert_eq!(
        (&c["ok"], &c["scope"]),
        (&json!(true), &json!("touched")),
        "{c}"
    );

    let lesson = r.record("lesson", "Rows need ids", &[], "Seen.");
    let linked = r.record(
        "decision",
        "Rows carry the lesson",
        &["--link", &format!("depends_on:{lesson}")],
        "Why.",
    );
    r.rm(&format!(".ktesio/lessons/{lesson}.md"));
    let d1 = r.record(
        "decision",
        "Rows sort by time",
        &["--subject", "row order"],
        "A.",
    );
    let d2 = r.record(
        "decision",
        "Rows sort by id",
        &["--subject", "row order"],
        "B.",
    );
    let e1 = r.record(
        "decision",
        "Pages hold 50 rows",
        &["--subject", "page size"],
        "A.",
    );
    r.record(
        "decision",
        "Phones get 50 rows too",
        &[
            "--subject",
            "page size",
            "--link",
            &format!("depends_on:{e1}"),
        ],
        "B.",
    );
    let dropped = r.record(
        "decision",
        "Exports are XML",
        &["--tag", "status-rejected"],
        "Old.",
    );
    let history = r.record(
        "decision",
        "Exports were zipped",
        &["--tag", "status-rejected", "--tag", "history"],
        "Old.",
    );
    let gone = r.record(
        "decision",
        "The gone file stays small",
        &["--path", "src/gone.txt"],
        "Why.",
    );
    let stale = r.record(
        "decision",
        "Source files hold one line",
        &["--path", "src"],
        "Why.",
    );
    r.record("lesson", "Source is small", &["--path", "src"], "Seen.");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "records"]);

    r.put(".ktesio/decisions/dec-broken.md", "not a record\n");
    r.put("src/a.txt", "changed\n");
    for i in 1..=3 {
        r.put(&format!("src/x{i}.txt"), "x\n");
    }
    let fresh = r.record(
        "decision",
        "Source files are text",
        &["--path", "src"],
        "Written with the change.",
    );

    let o = r.run(&["check", "--json"], "");
    assert_eq!(o.status.code(), Some(1));
    let c: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(c["ok"], false, "{c}");
    let inv = findings(&c, "invalid");
    assert_eq!(inv.len(), 1, "{c}");
    assert!(
        inv[0]["id"].as_str().unwrap().ends_with("dec-broken.md"),
        "{c}"
    );
    let broken = findings(&c, "broken-link");
    assert_eq!(broken.len(), 1, "{c}");
    assert_eq!(broken[0]["id"], linked.as_str());
    assert!(broken[0]["msg"].as_str().unwrap().contains(&lesson), "{c}");
    let contra = findings(&c, "contradiction");
    assert_eq!(contra.len(), 1, "only row order: {c}");
    let msg = contra[0]["msg"].as_str().unwrap();
    assert!(
        msg.contains(&d1) && msg.contains(&d2) && msg.contains("\"row order\""),
        "{msg}"
    );
    let drop = findings(&c, "dropped");
    assert_eq!(drop.len(), 1, "{c}");
    assert_eq!(drop[0]["id"], dropped.as_str());
    assert!(
        drop[0]["msg"].as_str().unwrap().contains("marked rejected"),
        "{c}"
    );
    assert!(
        !c.to_string().contains(&history),
        "history is left alone: {c}"
    );
    let st = findings(&c, "stale");
    assert_eq!(st.len(), 1, "{c}");
    assert_eq!(st[0]["id"], stale.as_str());
    assert!(
        st[0]["msg"]
            .as_str()
            .unwrap()
            .contains("covers changed code: src/a.txt, src/x1.txt, src/x2.txt and 1 more"),
        "{c}"
    );
    assert!(
        !c.to_string().contains(&fresh),
        "written with the code: {c}"
    );
    assert!(findings(&c, "gone").is_empty(), "touched scope: {c}");

    let c = r.out(&["check", "--all", "--json"], "");
    assert_eq!(c["scope"], "all", "{c}");
    let g = findings(&c, "gone");
    assert_eq!(g.len(), 1, "{c}");
    assert_eq!(g[0]["id"], gone.as_str());
    assert_eq!(
        g[0]["msg"],
        format!("{gone} names src/gone.txt, which matches no file")
    );
}

/// In a repo whose history uses conventional commits, two tasks with the
/// same goal still get two different subjects, each with its trailers.
#[test]
fn repeated_goals_get_distinct_subjects() {
    let r = Repo::new("subjects");
    for i in 0..5 {
        r.put(&format!("src/h{i}.txt"), "x\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", &format!("feat: history {i}")]);
    }
    let p = r.plan(json!({"tasks": [
        {"goal": "Fix the widget", "files": ["src/w1.txt"], "kind": "fix"},
        {"goal": "Fix the widget", "files": ["src/w2.txt"], "kind": "fix"}
    ]}));
    let t = ids(&p);
    r.put("src/w1.txt", "x\n");
    assert_eq!(r.verify(&[&t[0], "--commit"])["next"], "done");
    r.put("src/w2.txt", "x\n");
    assert_eq!(r.verify(&[&t[1], "--commit"])["next"], "done");
    assert_eq!(r.committed(), ["src/w2.txt"]);
    let subjects = r.git(&["log", "-2", "--format=%s"]);
    let s: Vec<&str> = subjects.lines().collect();
    assert_eq!(s.len(), 2);
    assert_ne!(s[0], s[1], "{subjects}");
    assert!(r.body().contains(&format!("Ktesio-Task: {}", t[1])));
    let prev = r.git(&["log", "-1", "--skip=1", "--format=%B"]);
    assert!(prev.contains(&format!("Ktesio-Task: {}", t[0])), "{prev}");
}

/// A detected `cargo test` runs only for the crates a change touches and
/// the ones that depend on them (never z, which uses neither), for the
/// whole workspace when the root
/// manifest changes, and not at all when no crate changed.
#[test]
fn detected_cargo_test_is_scoped_to_the_change() {
    let r = Repo::new("cargo");
    let fake = r.dir.join("bin/cargo");
    std::fs::create_dir_all(fake.parent().unwrap()).unwrap();
    exe::write_exe(&fake, "#!/bin/sh\necho \"stand-in cargo $*\"\n");
    r.put(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/x\", \"crates/y\", \"crates/z\"]\n",
    );
    r.put(
        "crates/x/Cargo.toml",
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    );
    r.put("crates/x/src/lib.rs", "pub fn x() {}\n");
    r.put(
        "crates/y/Cargo.toml",
        "[package]\nname = \"y\"\nversion = \"0.1.0\"\n\n[dependencies]\nx = { path = \"../x\" }\n",
    );
    r.put("crates/y/src/lib.rs", "pub fn y() {}\n");
    r.put(
        "crates/z/Cargo.toml",
        "[package]\nname = \"z\"\nversion = \"0.1.0\"\n",
    );
    r.put("crates/z/src/lib.rs", "pub fn z() {}\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "crates"]);
    let cargo = |v: &Value| -> Vec<String> {
        v["ran"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["cmd"].as_str().unwrap().to_string())
            .filter(|c| c.starts_with("cargo "))
            .collect()
    };

    r.put("docs/notes.md", "notes\n");
    let v = r.verify(&["Write the notes"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(cargo(&v).is_empty(), "no crate changed: {v}");
    r.rm("docs");

    r.put("crates/x/src/lib.rs", "pub fn x() -> u8 { 1 }\n");
    let v = r.verify(&["Change x"]);
    assert_eq!(v["pass"], true, "{v}");
    let c = cargo(&v);
    assert_eq!(c.len(), 1, "{v}");
    assert!(
        c[0].starts_with("cargo test --quiet -p ")
            && c[0].contains(" -p x")
            && c[0].contains(" -p y"),
        "x and its dependent y: {v}"
    );
    r.git(&["checkout", "--", "crates/x/src/lib.rs"]);

    r.put("crates/y/src/lib.rs", "pub fn y() -> u8 { 2 }\n");
    let v = r.verify(&["Change y"]);
    assert_eq!(cargo(&v), ["cargo test --quiet -p y"], "{v}");
    r.git(&["checkout", "--", "crates/y/src/lib.rs"]);

    r.put(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/x\", \"crates/y\", \"crates/z\"]\nresolver = \"2\"\n",
    );
    let v = r.verify(&["Set the resolver"]);
    assert_eq!(
        cargo(&v),
        ["cargo test --quiet"],
        "the whole workspace: {v}"
    );
}

/// int-xjap1d#ac1 int-xjap1d#ac2: changing a callback does not prove a label changed.
#[test]
fn copy_review_explains_each_path_before_commit() {
    let r = Repo::new("copy-review");
    let fixture = "tests/offline/Browser fixture.tsx";
    let component = "src/Button.tsx";
    let old =
        r#"export const A = () => <button onClick={() => setState("hidden")}>Previous</button>;"#;
    let callback = old.replace("hidden", "private-state");
    let label = old.replace("Previous", "Private label");
    r.put(fixture, old);
    r.put(component, old);
    r.config("\n[verify]\ndetect = false\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "seed UI"]);
    let p = r.plan(
        json!({"tasks":[{"goal":"Exercise browser state","kind":"test",
        "files":[fixture,component],"check":"git diff --check"}]}),
    );
    let task = &ids(&p)[0];
    let by_type = json!({"path":fixture,"reason":"file_extension"});
    let by_text = json!({"path":component,"reason":"jsx_text"});
    r.put(fixture, &callback);
    let v = r.verify(&[task]);
    assert_eq!(v["review"]["copy_triggers"], json!([by_type]), "{v}");
    assert!(lenses(&v).contains(&"ux".into()) && lenses(&v).contains(&"copy".into()));
    assert!(
        has_flag(&v, "file extension") && has_flag(&v, fixture),
        "{v}"
    );
    assert!(!has_flag(&v, "user-facing files changed"), "{v}");

    r.put(fixture, old);
    r.put(component, &label);
    let v = r.verify(&[task]);
    assert_eq!(v["review"]["copy_triggers"], json!([by_text]), "{v}");
    assert!(has_flag(&v, "JSX text") && has_flag(&v, component), "{v}");

    r.put(fixture, &callback);
    let v = r.verify(&[task, "--commit"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(v["sha"].is_string(), "{v}");
    let triggers = v["review"]["copy_triggers"].as_array().unwrap();
    assert_eq!(triggers.len(), 2);
    assert!(
        triggers.contains(&by_type) && triggers.contains(&by_text),
        "{v}"
    );
    for source in ["Previous", "Private label", "private-state", "setState"] {
        assert!(!v.to_string().contains(source), "{v}");
    }
}

/// int-xjap1d#ac3: never exempt fixtures or email, and preserve the quiet filter.
#[test]
fn copy_review_keeps_uncertain_paths_and_skips_comments() {
    let r = Repo::new("copy-rules");
    let fixture = "test/story.jsx";
    r.put(fixture, "const x = <span>Hello</span>;\n");
    r.put("test/helper.tsx", "const value = 42;\n");
    r.put("src/partial.tsx", "const x = <span>before</span>;\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "seed"]);
    r.put("test/helper.tsx", "// note\nconst value = 42;\n");
    let v = r.verify(&["Comments"]);
    assert!(v["review"].get("copy_triggers").is_none(), "{v}");
    assert!(!lenses(&v).contains(&"copy".into()));

    r.put(fixture, "const x = <span>Changed</span>;\n");
    r.put("mail/welcome.html", "<p>Message</p>");
    r.put("locales/en.json", "{}");
    r.put("src/partial.tsx", "const x = <");
    let v = r.verify(&["Edit templates"]);
    let triggers = v["review"]["copy_triggers"].as_array().unwrap();
    assert_eq!(triggers.len(), 4, "{v}");
    for (path, reason) in [
        (fixture, "jsx_text"),
        ("mail/welcome.html", "file_extension"),
        ("locales/en.json", "catalog_path"),
        ("src/partial.tsx", "file_extension"),
    ] {
        assert!(
            triggers.contains(&json!({"path":path,"reason":reason})),
            "{v}"
        );
    }
}
