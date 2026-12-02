//! `plan` sizes named files the index doesn't hold from the working tree,
//! and a docs or chore task takes its risk floor from `[guard.risk]` alone,
//! not from the tags of records that share a path with it (int-ebyr4z).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build set up and no model.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-plansize-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("docs/adr.md", &"A line of the design record.\n".repeat(10));
        r.put(
            "mise.toml",
            "[tools]\n\"github:Ktesio/build\" = \"0.0.16\"\n",
        );
        r.git(&["add", "-A"]);
        r.git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "start",
        ]);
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
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that reads no stdin may close it first.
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
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// A decision with `tags` over `paths`; the path of its file.
    fn decision(&self, title: &str, paths: &[&str], tags: &[&str]) -> String {
        let mut a = vec!["record", "decision", "--title", title, "--json"];
        for p in paths {
            a.extend(["--path", p]);
        }
        for t in tags {
            a.extend(["--tag", t]);
        }
        self.ok(&a, "Why it was decided.")["path"]
            .as_str()
            .unwrap()
            .to_string()
    }
    /// The one task `plan` returns for `task`.
    fn plan(&self, task: Value) -> Value {
        let v = self.ok(&["plan", "--json"], &json!({"tasks": [task]}).to_string());
        v["tasks"][0].clone()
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

/// int-ebyr4z#ac1: named files the index doesn't hold (here new
/// record files under `.ktesio/`) count their lines from the working tree.
#[test]
fn unindexed_files_are_sized_from_disk() {
    let r = Repo::new("size");
    let mut files = vec!["docs/adr.md".to_string()];
    for n in 0..5 {
        files.push(r.decision(&format!("Pin number {n}"), &["mise.toml"], &["tooling"]));
    }
    let lines: usize = files
        .iter()
        .map(|f| {
            std::fs::read_to_string(r.root().join(f))
                .unwrap()
                .lines()
                .count()
        })
        .sum();
    let t = r
        .plan(json!({"goal": "Record the pin and its decisions", "kind": "chore", "files": files}));
    let w = why(&t);
    assert!(
        w.contains(&format!("large: 6 files, {lines} lines")),
        "{lines}: {w:?}"
    );
}

/// int-ebyr4z#ac2: a chore task over files that a decision tagged
/// `security` and `migration` covers is not floored by those tags; why
/// says so, and the task keeps the tags it carries.
#[test]
fn record_tags_leave_a_chore_floor_alone() {
    let r = Repo::new("chore");
    r.decision(
        "Retire the old tracker",
        &["docs/adr.md", "mise.toml"],
        &["migration", "security", "process"],
    );
    let task = json!({"goal": "Restate the design record paragraph", "kind": "chore", "files": ["docs/adr.md"]});
    let t = r.plan(task);
    let w = why(&t);
    assert_eq!(t["tier"], "fast", "{w:?}");
    assert!(
        w.contains(&"record tags migration,security leave a chore task's floor alone".to_string()),
        "{w:?}"
    );
    assert!(!w.iter().any(|x| x.contains("raise the floor")), "{w:?}");
    assert_eq!(t["tags"], json!(["migration", "process", "security"]));
}

/// int-ebyr4z#ac3: the near misses keep the floor: the same files as
/// a `fix`, a chore guessed from the goal rather than given, and a chore
/// whose files `[guard.risk]` in ktesio.toml tags.
#[test]
fn code_kinds_and_guard_risk_keep_the_floor() {
    let r = Repo::new("near");
    r.decision(
        "Retire the old tracker",
        &["docs/adr.md"],
        &["migration", "security"],
    );
    let fix = r.plan(
        json!({"goal": "Fix the design record paragraph", "kind": "fix", "files": ["docs/adr.md"]}),
    );
    assert_eq!(fix["tier"], "balanced", "{:?}", why(&fix));
    assert!(
        why(&fix).contains(&"risk tags migration,security raise the floor".to_string()),
        "{:?}",
        why(&fix)
    );
    // A chore guessed from a word in the goal, not given by the plan.
    let guessed =
        r.plan(json!({"goal": "Bump the pin in the design record", "files": ["docs/adr.md"]}));
    assert_eq!(guessed["kind"], "chore");
    assert_eq!(guessed["tier"], "balanced", "{:?}", why(&guessed));

    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[guard]\nrisk = { security = [\"docs/**\"] }\n",
    );
    let chore = r.plan(json!({"goal": "Restate the design record paragraph", "kind": "chore", "files": ["docs/adr.md"]}));
    assert_eq!(chore["tier"], "balanced", "{:?}", why(&chore));
    assert!(
        why(&chore).contains(&"risk tags security raise the floor".to_string()),
        "{:?}",
        why(&chore)
    );
}
