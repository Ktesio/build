//! End-to-end: a task no model ran for counts 0 tokens, and each `digest`
//! cost row says how much of it is an estimate.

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
        let dir =
            std::env::temp_dir().join(format!("ktesio-nomodel-{name}-{}", std::process::id()));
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
    /// The tasks a plan made: (id, tier).
    fn plan(&self, v: Value) -> Vec<(String, String)> {
        let p = self.ok(&["plan", "--json"], &v.to_string());
        p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t["id"].as_str().unwrap().to_string(),
                    t["tier"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }
    /// The tokens and estimated mark stored for a task's outcome.
    fn outcome(&self, task: &str) -> (i64, bool) {
        let db =
            ktesio_store::rusqlite::Connection::open(self.root().join(".ktesio/cache/index.db"))
                .unwrap();
        db.query_row(
            "SELECT tokens, estimated FROM outcomes WHERE task=?1",
            [task],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_task_no_model_ran_for_counts_no_tokens() {
    let r = Repo::new("chore");
    let tasks = r.plan(json!({"tasks": [
        {"id": "count", "goal": "Count the story as done", "kind": "chore",
         "files": [".ktesio/migration/done-evidence.md"]},
        {"id": "code", "goal": "Change the code", "files": ["src/a.txt"]},
        {"id": "said", "goal": "Change the code again", "files": ["src/b.txt"]},
        {"id": "adr", "goal": "Write the design note", "kind": "docs",
         "files": [".ktesio/notes/design.md"]},
    ]}));
    let [(count, count_tier), (code, code_tier), (said, _), (adr, _)] = &tasks[..] else {
        panic!("{tasks:?}");
    };

    // int-5tyw19#ac1: a change only under .ktesio/, no tokens given: 0, not estimated.
    r.put(".ktesio/migration/done-evidence.md", "- story 1.1 done\n");
    let v = r.ok(&["verify", count, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.outcome(count), (0, false));

    // int-5tyw19#ac1: the same change by a task of another kind may be an
    // agent's work: it keeps the estimate.
    r.put(".ktesio/notes/design.md", "a note\n");
    let v = r.ok(&["verify", adr, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    let (adr_tokens, adr_est) = r.outcome(adr);
    assert!(adr_tokens > 0 && adr_est, "{adr_tokens} {adr_est}");

    // int-5tyw19#ac3: code with no count keeps its tier's estimate.
    r.put("src/a.txt", "two\n");
    let v = r.ok(&["verify", code, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    let (tokens, est) = r.outcome(code);
    assert!(tokens > 0 && est, "{tokens} {est}");

    // int-5tyw19#ac2: `--tokens 0` says no model ran: 0, not estimated.
    r.put("src/b.txt", "new\n");
    let v = r.ok(&["verify", said, "--commit", "--tokens", "0", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.outcome(said), (0, false));

    // int-5tyw19#ac4: each row says how much of it is an estimate.
    let d = r.ok(&["digest", "--since", "2000-01-01", "--peek", "--json"], "");
    let cost = d["cost"].as_array().unwrap();
    let est_tasks: i64 = cost
        .iter()
        .map(|c| c["estimated_tasks"].as_i64().unwrap())
        .sum();
    let est_tokens: i64 = cost
        .iter()
        .map(|c| c["estimated_tokens"].as_i64().unwrap())
        .sum();
    assert_eq!(est_tasks, 2, "{d}");
    assert_eq!(est_tokens, tokens + adr_tokens, "{d}");
    assert_eq!(d["estimated"], true);
    let text = d["text"].as_str().unwrap();
    assert!(text.contains("**Cost** · "), "{text}");
    // Each row names its own estimated part, from its JSON numbers.
    for c in cost {
        let line = text
            .lines()
            .find(|l| l.starts_with(&format!("| {} ", c["tier"].as_str().unwrap())))
            .unwrap_or_else(|| panic!("no row for {c}: {text}"));
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let (n, all) = (
            c["estimated_tasks"].as_i64().unwrap(),
            c["tasks"].as_i64().unwrap(),
        );
        let want = match n {
            0 => String::new(),
            n if n == all => "all".to_string(),
            1 => format!("{} for 1 task", thousands(&c["estimated_tokens"])),
            n => format!("{} for {n} tasks", thousands(&c["estimated_tokens"])),
        };
        assert_eq!(
            (cells[4], cells[5]),
            (thousands(&c["tokens"]).as_str(), want.as_str()),
            "{line:?}"
        );
    }
    assert!(
        text.contains(
            "\nEstimated: the tier's default figure, for tasks with no count reported.\n"
        ),
        "{text}"
    );
    // The chore's tier counts it at 0.
    let chore_row = cost
        .iter()
        .find(|c| c["tier"] == count_tier.as_str())
        .unwrap();
    assert!(chore_row["tasks"].as_i64().unwrap() >= 1, "{chore_row}");
    let _ = code_tier;
}

/// A JSON count as the digest's tables print it: `57250` as `57,250`.
fn thousands(n: &Value) -> String {
    let d = n.as_i64().unwrap().to_string();
    let mut s = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            s.push(',');
        }
        s.push(c);
    }
    s
}

#[test]
fn a_digest_of_counted_work_marks_no_estimate() {
    let r = Repo::new("counted");
    let tasks = r.plan(json!({"tasks": [
        {"id": "code", "goal": "Change the code", "files": ["src/a.txt"]},
    ]}));
    r.put("src/a.txt", "two\n");
    let v = r.ok(
        &[
            "verify",
            &tasks[0].0,
            "--commit",
            "--tokens",
            "1234",
            "--json",
        ],
        "",
    );
    assert_eq!(v["next"], "done", "{v}");
    let d = r.ok(&["digest", "--since", "2000-01-01", "--peek", "--json"], "");
    assert_eq!(d["estimated"], false, "{d}");
    assert_eq!(d["cost"][0]["estimated_tasks"], 0, "{d}");
    let text = d["text"].as_str().unwrap();
    assert!(
        text.contains("**Cost** · 1,234 tokens in 1 task; "),
        "{text}"
    );
    assert!(!text.to_lowercase().contains("estimated"), "{text}");
}
