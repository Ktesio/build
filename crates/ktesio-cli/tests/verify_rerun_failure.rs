//! A repo-wide check that fails after the task's own check passed: on the
//! machine (a full disk), or on tests the task never touched. The reply
//! says why each check ran, names the failing tests, and gives the commit
//! verify holds back.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, the given `[verify]` settings, and one
    /// planned task changing `src/a.txt` whose own check passes.
    fn new(name: &str, verify: &str) -> (Repo, String) {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-rerun-failure-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{verify}"),
        );
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let p = r.ok(
            &["plan", "--json"],
            r#"{"tasks": [{"goal": "Change a", "files": ["src/a.txt"], "check": "test -f src/a.txt"}]}"#,
        );
        let task = p["tasks"][0]["id"].as_str().unwrap().to_string();
        r.put("src/a.txt", "two\n");
        (r, task)
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git_in(&self, args: &[&str], stdin: &str) -> String {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn git(&self, args: &[&str]) -> String {
        self.git_in(args, "")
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
    /// `ktb verify` with `--json`: its reply, which must be a fail.
    fn fails(&self, args: &[&str]) -> Value {
        let mut all = vec!["verify"];
        all.extend_from_slice(args);
        all.push("--json");
        let o = self.run(&all, "");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
        assert_eq!(o.status.code(), Some(1), "{v}");
        assert_eq!(v["pass"], false, "{v}");
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn failure(v: &Value) -> &str {
    v["failure"].as_str().unwrap()
}

/// int-mevyk9#ac1: a full disk is the machine's failure: `infra`, and
/// `stop` with the remedy; a failing test is not.
#[test]
fn a_full_disk_stops_with_the_remedy() {
    let (r, task) = Repo::new(
        "disk",
        "commands = [\"echo 'error: could not write output: No space left on device (os error 28)'; exit 1\"]\n",
    );
    let v = r.fails(&[&task]);
    assert_eq!(v["ran"][1]["infra"], true, "{v}");
    assert_eq!(v["next"], "stop", "{v}");
    let f = failure(&v);
    assert!(f.starts_with("stopped: `echo"), "{f}");
    assert!(
        f.contains("failed on the machine, not on the code: the disk is full. Free disk space."),
        "{f}"
    );

    assert!(!f.contains("then run the task again"), "{f}");
    let (r, task) = Repo::new(
        "not-disk",
        "commands = [\"echo 'test disk_space_left ... FAILED'; exit 101\"]\n",
    );
    let v = r.fails(&[&task]);
    assert!(v["ran"][1].get("infra").is_none(), "{v}");
    assert_eq!(v["next"], "retry", "{v}");
}

/// int-mevyk9#ac2: each check says why it ran.
#[test]
fn each_check_says_why_it_ran() {
    let (r, task) = Repo::new(
        "why",
        "commands = [\"true\"]\n\n[[verify.rules]]\npath = \"src/**\"\nrequire = [\"it\"]\nlevels = { it = \"echo it\" }\n",
    );
    let ctl = r.ok(
        &[
            "record",
            "control",
            "--title",
            "Fails",
            "--check",
            "exit 3",
            "--severity",
            "error",
            "--json",
        ],
        "Why.",
    );
    let ctl = ctl["id"].as_str().unwrap();
    let v = r.fails(&[&task]);
    let why: Vec<&str> = v["ran"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["why"].as_str().unwrap())
        .collect();
    assert_eq!(
        why,
        [
            "the task's check",
            "[verify] commands",
            "[[verify.rules]] src/** requires it",
            &format!("control {ctl}")
        ],
        "{v}"
    );
}

/// int-mevyk9#ac3: the failing tests are named, from cargo, go and pytest
/// output.
#[test]
fn failing_tests_are_named() {
    let (r, task) = Repo::new(
        "named",
        "commands = [\"printf 'test net::binds_fixed_port ... FAILED\\\\ntest net::other ... ok\\\\n--- FAIL: TestSmoke (0.01s)\\\\nFAILED tests/test_x.py::test_sock - assert 1\\\\ntest result: FAILED. 1 passed; 1 failed\\\\n'; exit 101\"]\n",
    );
    let v = r.fails(&[&task]);
    assert_eq!(
        v["ran"][1]["failed"],
        serde_json::json!([
            "net::binds_fixed_port",
            "TestSmoke",
            "tests/test_x.py::test_sock"
        ]),
        "{v}"
    );
    assert!(
        failure(&v).contains(
            "failing tests: net::binds_fixed_port, TestSmoke, tests/test_x.py::test_sock"
        ),
        "{v}"
    );
}

/// int-mevyk9#ac4: with `--commit`, a repo-wide check that fails after the
/// task's own check passed leaves the commit to the person, with its
/// message and trailers; following it commits the work.
#[test]
fn the_held_commit_is_named() {
    let flaky = "commands = [\"echo 'test handoff::socket ... FAILED'; exit 101\"]\n";
    let (r, task) = Repo::new("held", flaky);
    let head = r.git(&["rev-parse", "HEAD"]);
    let v = r.fails(&[&task, "--commit"]);
    assert_eq!(r.git(&["rev-parse", "HEAD"]), head, "nothing is committed");
    let f = failure(&v);
    assert!(
        f.contains("Checks that passed are cached: verifying again runs only `echo"),
        "{f}"
    );
    let (_, msg) = f
        .split_once("run `git commit -F -` with this message on stdin:\n\n")
        .unwrap_or_else(|| panic!("{f}"));
    assert!(msg.contains(&format!("Ktesio-Task: {task}")), "{msg}");
    r.git(&["add", "src/a.txt"]);
    r.git_in(&["commit", "-q", "-F", "-"], msg);
    let trailers = r.git(&[
        "log",
        "-1",
        "--format=%(trailers:key=Ktesio-Task,valueonly)",
    ]);
    assert_eq!(trailers.trim(), task);

    // The caller's message is the one named, trailers still added.
    let (r, task) = Repo::new("message", flaky);
    let v = r.fails(&[&task, "--commit", "--message", "Fix the socket"]);
    let f = failure(&v);
    let (_, msg) = f
        .split_once("on stdin:\n\n")
        .unwrap_or_else(|| panic!("{f}"));
    assert!(msg.starts_with("Fix the socket\n\nKtesio-Task: "), "{msg}");

    // Without --commit there is nothing to hold back.
    let (r, task) = Repo::new("no-commit", flaky);
    let v = r.fails(&[&task]);
    assert!(!failure(&v).contains("git commit"), "{v}");
}

/// int-mevyk9#ac4: a failing task check or control gets no commit path.
#[test]
fn no_commit_path_past_the_task_check_or_a_control() {
    let (r, task) = Repo::new("own", "commands = [\"true\"]\n");
    std::fs::remove_file(r.root().join("src/a.txt")).unwrap();
    let v = r.fails(&[&task, "--commit"]);
    assert_eq!(v["ran"][0]["why"], "the task's check", "{v}");
    assert!(!failure(&v).contains("git commit"), "{v}");

    let (r, task) = Repo::new("control", "commands = [\"true\"]\n");
    r.ok(
        &[
            "record",
            "control",
            "--title",
            "Fails",
            "--check",
            "exit 3",
            "--severity",
            "error",
            "--json",
        ],
        "Why.",
    );
    let v = r.fails(&[&task, "--commit"]);
    assert!(!failure(&v).contains("git commit"), "{v}");
}

/// int-mevyk9#ac4: a coverage floor is no repo-wide test run: no commit
/// path past it either.
#[test]
fn no_commit_path_past_a_coverage_floor() {
    let (r, task) = Repo::new(
        "coverage",
        "commands = [\"true\"]\n\n[[verify.rules]]\npath = \"src/**\"\ncoverage = 90.0\ncoverage_cmd = \"echo 50%; exit 1\"\n",
    );
    let v = r.fails(&[&task, "--commit"]);
    assert_eq!(
        v["ran"][2]["why"], "[[verify.rules]] coverage floor for src/**",
        "{v}"
    );
    assert!(!failure(&v).contains("git commit"), "{v}");
}
