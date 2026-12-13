//! `verify --commit` leaves untracked tool droppings out of the commit
//! and names them: a `node_modules` link that a `node_modules/` ignore
//! rule doesn't match (int-aat1cp).
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-merge-junk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
    /// The paths the last commit changed.
    fn committed(&self) -> Vec<String> {
        self.git(&[
            "show",
            "-m",
            "--first-parent",
            "--name-only",
            "--format=",
            "HEAD",
        ])
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
    }
    /// A link at `rel` to a folder outside the repo, as a worktree's
    /// `node_modules` points at the main checkout's.
    fn link_out(&self, rel: &str) {
        let target = self.dir.join("elsewhere/node_modules");
        std::fs::create_dir_all(&target).unwrap();
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, p).unwrap();
    }
    fn untracked(&self) -> String {
        self.git(&["ls-files", "--others", "--exclude-standard"])
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_merge_leaves_untracked_links_and_files_out_and_names_them() {
    // int-aat1cp#ac1
    let r = Repo::new("merge");
    r.put(".gitignore", "node_modules/\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "ignore"]);
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/c.txt", "side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side work"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/a.txt", "main\n");
    r.git(&["commit", "-qam", "main work"]);
    r.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    r.link_out("apps/web/node_modules");
    r.put("notes.txt", "mine\n");
    r.put("src/a.txt", "resolved\n");

    let v = r.ok(&["verify", "merge", "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(
        r.git(&["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        3,
        "a merge commit"
    );
    let committed = r.committed();
    assert!(
        committed.contains(&"src/c.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        committed.contains(&"src/a.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        !committed.iter().any(|f| f.contains("node_modules")),
        "{committed:?}"
    );
    assert!(
        !committed.contains(&"notes.txt".to_string()),
        "{committed:?}"
    );
    let left = strings(&v["left_out"]);
    assert!(left.contains(&"apps/web/node_modules".to_string()), "{v}");
    assert!(left.contains(&"notes.txt".to_string()), "{v}");
    let flags = v["flags"].to_string();
    assert!(flags.contains("apps/web/node_modules"), "{v}");
    assert!(flags.contains("notes.txt"), "{v}");
    let still = r.untracked();
    assert!(still.contains("apps/web/node_modules"), "{still}");
    assert!(still.contains("notes.txt"), "{still}");
}

#[test]
fn tracked_leaves_an_untracked_link_out() {
    // int-aat1cp#ac2
    let r = Repo::new("tracked");
    r.put(".gitignore", "node_modules/\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "ignore"]);
    r.link_out("node_modules");
    r.link_out("packages/contracts/node_modules");
    r.put("src/a.txt", "two\n");

    let v = r.ok(
        &["verify", "change a", "--commit", "--tracked", "--json"],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.committed(), vec!["src/a.txt".to_string()], "{v}");
    let left = strings(&v["left_out"]);
    assert!(left.contains(&"node_modules".to_string()), "{v}");
    assert!(
        left.contains(&"packages/contracts/node_modules".to_string()),
        "{v}"
    );
}

#[test]
fn an_unignored_dropping_folder_is_named_once() {
    // int-aat1cp#ac3
    let r = Repo::new("folder");
    r.put("pkg/node_modules/a/b.js", "x\n");
    r.put("pkg/node_modules/c.js", "y\n");
    r.put("src/a.txt", "two\n");

    let v = r.ok(
        &["verify", "change a", "--commit", "--tracked", "--json"],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.committed(), vec!["src/a.txt".to_string()], "{v}");
    let left = strings(&v["left_out"]);
    assert_eq!(
        left.iter()
            .filter(|f| f.contains("node_modules"))
            .collect::<Vec<_>>(),
        vec!["pkg/node_modules"],
        "{v}"
    );
}

#[test]
fn droppings_are_no_change_and_never_staged() {
    // int-aat1cp#ac3: droppings alone are no change for a planned task, and
    // once it changes its file they stay out, named, with no link hint
    // when no `node_modules` is among them.
    let r = Repo::new("planned");
    let plan = serde_json::json!({"tasks": [
        {"goal": "Change a", "files": ["src/a.txt"], "check": "true"}
    ]});
    let p = r.ok(&["plan", "--json"], &plan.to_string());
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/__pycache__/a.cpython-312.pyc", "x");
    r.put(".DS_Store", "x");
    let o = r.run(&["verify", &t, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    assert_eq!(v["pass"], false, "{v}");
    assert!(v["failure"].to_string().contains("no changes"), "{v}");

    r.put("src/a.txt", "two\n");
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let committed = r.committed();
    assert!(
        committed.contains(&"src/a.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        !committed
            .iter()
            .any(|f| f.contains("pycache") || f.contains("DS_Store")),
        "{committed:?}"
    );
    let left = strings(&v["left_out"]);
    assert!(left.contains(&".DS_Store".to_string()), "{v}");
    assert!(left.contains(&"src/__pycache__".to_string()), "{v}");
    let flags = v["flags"].to_string();
    assert!(flags.contains("doesn't ignore"), "{v}");
    assert!(!flags.contains("also matches a link"), "{v}");
}
