//! End-to-end: a `ktb-triage` verdict routes the task it was given for,
//! not later tasks of the same kind (#267). Cites int-ymvdz3.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\n");
        r.put("src/x.rs", "pub fn x() {}\n");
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        c.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn plan(&self, input: Value) -> Value {
        self.ok(&["plan", "--json"], &input.to_string())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn why(t: &Value) -> Vec<String> {
    t["why"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

/// int-ymvdz3#ac1, int-ymvdz3#ac2, int-ymvdz3#ac3: the verdict stays
/// with its task through re-plans; another chore is spared triage, named
/// by the task it came from, and routed on its own signals.
#[test]
fn a_verdict_routes_only_its_own_task() {
    let r = Repo::new("triage-own-task");
    let a = r.plan(json!({"tasks": [{"goal": "Tidy", "kind": "chore"}]}));
    let slice = a["slice"].as_str().unwrap().to_string();
    let t0 = a["tasks"][0].clone();
    let id = t0["id"].as_str().unwrap().to_string();
    assert_eq!(t0["needs_triage"], true, "vague: {t0}");
    let own_tier = t0["tier"].as_str().unwrap().to_string();
    assert_ne!(own_tier, "deep", "{t0}");

    let b =
        r.plan(json!({"slice": slice, "triage": [{"task": 0, "tier": "deep", "effort": "max"}]}));
    let t = &b["tasks"][0];
    assert_eq!(
        (&t["tier"], &t["effort"]),
        (&json!("deep"), &json!("max")),
        "{t}"
    );
    assert!(why(t).contains(&"triage verdict".to_string()), "{t}");

    // Another chore, in a new slice: not triaged, not given the verdict.
    let c = r.plan(json!({"tasks": [{"goal": "Bump", "kind": "chore"}]}));
    let t = &c["tasks"][0];
    assert_ne!(t["needs_triage"], true, "{t}");
    assert_eq!(t["tier"], json!(own_tier), "its own signals: {t}");
    assert_ne!(t["effort"], json!("max"), "{t}");
    let w = why(t);
    assert!(
        w.iter()
            .any(|l| l.contains(&id) && l.contains("not triaged")),
        "names the task the verdict was for: {w:?}"
    );
    assert!(
        !w.iter().any(|l| l.contains("cached triage verdict")),
        "{w:?}"
    );

    // The slice re-planned as it stands keeps its task's verdict.
    let d = r.plan(json!({"slice": slice}));
    let t = &d["tasks"][0];
    assert_eq!(
        (&t["tier"], &t["effort"]),
        (&json!("deep"), &json!("max")),
        "{t}"
    );
    assert!(!why(t).iter().any(|l| l.contains("not triaged")), "{t}");

    // A changed goal is another task: the verdict no longer applies.
    let e = r.plan(
        json!({"slice": slice, "tasks": [{"id": id, "goal": "Tidy the logs", "kind": "chore"}]}),
    );
    let t = &e["tasks"][0];
    assert_eq!(t["id"], json!(id), "{e}");
    assert_ne!(t["effort"], json!("max"), "{t}");
    assert_ne!(t["tier"], json!("deep"), "{t}");
    // Nor does it spare another chore: no chore was triaged as it stands.
    assert_eq!(t["needs_triage"], true, "{t}");
}

/// int-ymvdz3#ac2, int-ymvdz3#ac3: in one re-plan, a verdict for a later
/// task spares an earlier one of its kind; once that task changes, or its
/// slice is closed, it spares none.
#[test]
fn a_verdict_spares_by_its_task_as_it_stands() {
    let r = Repo::new("triage-order");
    let tasks = json!([{"goal": "Tidy", "kind": "chore"}, {"goal": "Sweep", "kind": "chore"}]);
    let a = r.plan(json!({"tasks": tasks}));
    let slice = a["slice"].as_str().unwrap().to_string();
    let ids: Vec<String> = a["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    let b = r.plan(json!({"slice": slice, "triage": [{"task": 1, "tier": "deep"}]}));
    let t0 = &b["tasks"][0];
    assert_ne!(t0["needs_triage"], true, "{t0}");
    assert!(why(t0).iter().any(|w| w.contains(&ids[1])), "{t0}");
    assert_eq!(b["tasks"][1]["tier"], json!("deep"), "{b}");

    let c = r.plan(json!({"slice": slice, "tasks": [
        {"id": ids[0], "goal": "Tidy", "kind": "chore"},
        {"id": ids[1], "goal": "Sweep up", "kind": "chore"}
    ]}));
    for t in c["tasks"].as_array().unwrap() {
        assert_eq!(t["needs_triage"], true, "{t}");
    }

    let d = r.plan(json!({"slice": slice, "triage": [{"task": 1, "tier": "deep"}]}));
    assert_ne!(d["tasks"][0]["needs_triage"], true, "{d}");
    r.plan(json!({"slice": slice, "close": true}));
    let e = r.plan(json!({"tasks": [{"goal": "Bump", "kind": "chore"}]}));
    assert_eq!(e["tasks"][0]["needs_triage"], true, "{e}");
}

/// int-ymvdz3#ac4: a verdict an earlier build stored by kind gives no tier
/// and spares no triage.
#[test]
fn verdicts_stored_by_kind_are_not_read() {
    let r = Repo::new("triage-old-kind");
    // Opens the cache, as any command does.
    r.plan(json!({"tasks": [{"goal": "Add the parser module for rows", "kind": "feature"}]}));
    let db = r.root().join(".ktesio/cache/index.db");
    let c = ktesio_store::rusqlite::Connection::open(&db).unwrap();
    c.execute(
        "INSERT INTO triage(kind, tier, effort, at) VALUES('chore', 'deep', 'max', 1)",
        [],
    )
    .unwrap();
    drop(c);
    let p = r.plan(json!({"tasks": [{"goal": "Bump", "kind": "chore"}]}));
    let t = &p["tasks"][0];
    assert_eq!(t["needs_triage"], true, "{t}");
    assert_ne!(t["tier"], json!("deep"), "{t}");
}
