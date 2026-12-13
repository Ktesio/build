//! `verify --commit` while another git holds `.git/index.lock`: it waits the
//! lock out and commits, and a lock that stays ends in an error naming it,
//! with nothing of the attempt staged. A commit that fails unstages only
//! what the attempt staged.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo whose one check runs `check`, and a change to verify.
    fn new(name: &str, check: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-index-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        let o = r.run(&["init", "--host", "claude", "--json"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        // No vectors are needed here, and no test may fetch a model.
        r.put(
            "ktesio.toml",
            &format!(
                "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\n"
            ),
        );
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r.put("src/a.txt", "two\n");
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
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        // A `git` in `bin/` (a test's shim) comes first.
        let path = format!(
            "{}:{}:{}",
            self.dir.join("bin").display(),
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// Plan `tasks` (JSON) and return the task ids.
    #[cfg(unix)]
    fn plan(&self, tasks: &str) -> Vec<String> {
        let f = self.dir.join("plan.json");
        std::fs::write(&f, format!("{{\"tasks\": {tasks}}}")).unwrap();
        let o = self.run(&["plan", "--file", &f.display().to_string(), "--json"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    }
    /// A `git` in `bin/` that logs its arguments and runs the `case` arms
    /// `cases` before the real git; `$REAL` names the real one. Returns
    /// the log's path.
    #[cfg(unix)]
    fn shim(&self, cases: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let real = Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
        let log = self.dir.join("git.log");
        let shim = self.dir.join("bin/git");
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        std::fs::write(
            &shim,
            format!(
                "#!/bin/sh\nREAL='{real}'\necho \"$*\" >> '{}'\ncase \" $* \" in\n{cases}\nesac\nexec \"$REAL\" \"$@\"\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        log
    }
    /// A pre-commit hook that refuses every commit.
    #[cfg(unix)]
    fn refuse_commits(&self) {
        use std::os::unix::fs::PermissionsExt;
        let hook = self.root().join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7j94kj#ac1: the check takes `.git/index.lock`, as a sibling's
/// commit would, and lets it go 600 ms later. The verify that reaches its
/// commit in that window waits and commits the change.
#[test]
fn a_lock_let_go_soon_is_waited_out() {
    let r = Repo::new(
        "soon",
        "touch .git/index.lock; (sleep 0.6; rm -f .git/index.lock) >/dev/null 2>&1 &",
    );
    let o = r.run(&["verify", "Change a", "--commit", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    assert!(
        o.status.success(),
        "{v} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!v["sha"].as_str().unwrap_or("").is_empty(), "{v}");
    assert_eq!(
        r.git(&["show", "--name-only", "--format=", "HEAD"]),
        "src/a.txt\n"
    );
    assert_eq!(r.git(&["status", "--porcelain", "--", "src"]), "");
}

/// int-7j94kj#ac1: a lock nobody lets go fails the verify after about
/// 3 s, with an error naming the lock and a sibling's commit hook, and
/// nothing of the attempt staged.
#[test]
fn a_lock_that_stays_is_named() {
    let r = Repo::new("stays", "touch .git/index.lock");
    let t0 = Instant::now();
    let o = r.run(&["verify", "Change a", "--commit", "--json"]);
    let took = t0.elapsed();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{err}");
    assert!(
        err.contains("index.lock") && err.contains("commit hook"),
        "{err}"
    );
    assert!(
        took >= Duration::from_millis(2500),
        "gave up after {took:?}"
    );
    std::fs::remove_file(r.root().join(".git/index.lock")).unwrap();
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(r.git(&["log", "--format=%s"]), "start\n");
}

/// int-7j94kj#ac1: when the commit gives up on a lock that stays, the
/// index restore tries once instead of waiting: a sibling's commit landing
/// meanwhile must not get its reversal staged. A `git` shim takes the lock
/// as the commit starts, the way a sibling's would.
#[cfg(unix)]
#[test]
fn a_commit_that_loses_the_lock_restores_without_waiting() {
    let r = Repo::new("restore", "true");
    let lock = r.root().join(".git/index.lock");
    let log = r.shim(&format!("*' commit -q '*) : > '{}';;", lock.display()));
    let o = r.run(&["verify", "Change a", "--commit", "--json"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{err}");
    assert!(
        err.contains("index.lock") && err.contains("not restored"),
        "{err}"
    );
    let calls = std::fs::read_to_string(&log).unwrap();
    let restores = calls.lines().filter(|l| l.contains(" reset -q ")).count();
    assert_eq!(restores, 1, "{calls}");
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(r.git(&["log", "--format=%s"]), "start\n");
}

/// int-7j94kj#ac2: a commit that fails unstages only what the attempt
/// staged. A path staged before verify and one a sibling stages as the
/// commit starts both stay staged, and git keeps its cached file stats:
/// `git diff-files` lists only the task's real change, not every file.
#[cfg(unix)]
#[test]
fn a_failed_commit_restores_only_its_own_paths() {
    let r = Repo::new("own", "true");
    let t = r.plan(r#"[{"goal": "Change a", "files": ["src/a.txt"]}]"#);
    r.put("src/early.txt", "staged before\n");
    r.git(&["add", "src/early.txt"]);
    r.put("src/sib.txt", "a sibling's\n");
    let root = r.root();
    r.shim(&format!(
        "*' commit -q '*) \"$REAL\" -C '{}' add src/sib.txt </dev/null;;",
        root.display()
    ));
    r.refuse_commits();
    let o = r.run(&["verify", &t[0], "--commit", "--json"]);
    assert!(
        !o.status.success(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert_eq!(
        r.git(&["diff", "--cached", "--name-only"]),
        "src/early.txt\nsrc/sib.txt\n"
    );
    assert_eq!(r.git(&["diff-files", "--name-only"]), "src/a.txt\n");
    assert_eq!(r.git(&["log", "--format=%s"]), "start\n");
}

/// int-7j94kj#ac2: a staging step that fails after an earlier one wrote
/// the index restores it too: the task's staged edit does not stay
/// staged for the next verify to claim.
#[cfg(unix)]
#[test]
fn a_failed_staging_step_restores_the_index() {
    let r = Repo::new("stage", "true");
    r.put("src/old.txt", "old\n");
    r.git(&["add", "src/old.txt"]);
    r.git(&["commit", "-qm", "old"]);
    let t = r.plan(r#"[{"goal": "Change a, drop old", "files": ["src/a.txt", "src/old.txt"]}]"#);
    std::fs::remove_file(r.root().join("src/old.txt")).unwrap();
    r.shim("*' rm -q --cached '*) echo 'fatal: refused' >&2; exit 128;;");
    let o = r.run(&["verify", &t[0], "--commit", "--json"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && err.contains("refused"), "{err}");
    assert!(!err.contains("not restored"), "{err}");
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        r.git(&["diff-files", "--name-only"]),
        "src/a.txt\nsrc/old.txt\n"
    );
}
