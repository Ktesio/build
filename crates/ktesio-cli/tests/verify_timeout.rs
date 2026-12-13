//! `verify --timeout` and `KTESIO_VERIFY_TIMEOUT_S`: more time for the
//! checks of one verify, never written to the repo, and a check stopped at
//! the timeout told apart from one that failed.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo whose one check sleeps 2 s, with `[verify] timeout_s = 1`
    /// committed, and a change to verify.
    fn new(name: &str, check: &str) -> Repo {
        Repo::with(
            name,
            &format!("[verify]\ndetect = false\ncommands = [{check:?}]\ntimeout_s = 1\n"),
        )
    }
    /// The same with its own `[verify]` settings.
    fn with(name: &str, verify: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-verify-timeout-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        let o = r.run(&["init", "--host", "claude", "--json"], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        // No vectors are needed here, and no test may fetch a model.
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n\n{verify}"),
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
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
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
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// `ktb verify` with `--json`: its exit code and reply.
    fn verify(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, Value) {
        let mut all = vec!["verify"];
        all.extend_from_slice(args);
        all.push("--json");
        let o = self.run(&all, env);
        let reply = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
        (o.status.code().unwrap_or(-1), reply)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const SETTING: &str = "[verify]\ndetect = false\ncommands = [\"sleep 2\"]\ntimeout_s = 1\n";

/// int-k2wyh0#ac1: `--timeout` gives this verify's checks more time than
/// `[verify] timeout_s`, and the commit holds the task's change only.
#[test]
fn flag_gives_one_verify_more_time() {
    let r = Repo::new("flag", "sleep 2");
    let (code, v) = r.verify(&["Change a", "--commit", "--timeout", "60"], &[]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["pass"], true, "{v}");
    assert!(v["ran"][0].get("timeout").is_none(), "{v}");
    // Nothing was written to the repo's settings, nor committed with them.
    assert!(r.read("ktesio.toml").ends_with(SETTING));
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/a.txt", "{files}");
    assert_eq!(r.git(&["status", "--porcelain"]).trim(), "");
}

/// int-k2wyh0#ac2: the variable gives every verify in its process more
/// time; `--timeout` wins over it.
#[test]
fn variable_gives_more_time_and_the_flag_wins() {
    let r = Repo::new("env", "sleep 2");
    let env = [("KTESIO_VERIFY_TIMEOUT_S", "60")];
    let (code, v) = r.verify(&["Change a", "--timeout", "1"], &env);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ran"][0]["timeout"], true, "{v}");
    let (code, v) = r.verify(&["Change a"], &env);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["pass"], true, "{v}");
}

/// int-k2wyh0#ac2: a value that is not seconds above 0 is refused before
/// any check runs.
#[test]
fn bad_values_are_refused_before_anything_runs() {
    let r = Repo::new("bad", "touch ran.txt");
    for (args, env, says) in [
        (vec!["--timeout", "0"], vec![], "--timeout"),
        (vec!["--timeout", "soon"], vec![], "--timeout"),
        (
            vec![],
            vec![("KTESIO_VERIFY_TIMEOUT_S", "soon")],
            "KTESIO_VERIFY_TIMEOUT_S",
        ),
        (
            vec![],
            vec![("KTESIO_VERIFY_TIMEOUT_S", "0")],
            "KTESIO_VERIFY_TIMEOUT_S",
        ),
    ] {
        let mut all = vec!["verify", "Change a", "--json"];
        all.extend(args.iter().copied());
        let o = r.run(&all, &env);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{args:?} {env:?}: {err}");
        assert!(err.contains(says), "{err}");
        assert!(!r.root().join("ran.txt").exists(), "{args:?} {env:?}");
    }
}

/// int-k2wyh0#ac2: `ktb run` refuses a bad variable before it starts a
/// host, so no attempt is paid for.
#[test]
fn run_refuses_a_bad_variable_before_any_host() {
    let r = Repo::new("run", "true");
    let host = r.dir.join("host.sh");
    let mark = r.dir.join("host-started");
    std::fs::write(&host, format!("#!/bin/sh\ntouch {}\n", mark.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    r.put(
        "plan.json",
        r#"{"tasks": [{"goal": "Change a", "files": ["src/a.txt"], "check": "true"}]}"#,
    );
    let o = r.run(&["plan", "--file", "plan.json", "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let host = host.to_str().unwrap();
    let o = r.run(
        &["run", "--host", "claude", "--json"],
        &[
            ("KTESIO_CLAUDE_BIN", host),
            ("KTESIO_VERIFY_TIMEOUT_S", "soon"),
        ],
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(err.contains("KTESIO_VERIFY_TIMEOUT_S"), "{err}");
    assert!(!mark.exists());
}

/// int-k2wyh0#ac3: a coverage command stopped at the timeout is told
/// apart the same way.
#[test]
fn a_coverage_timeout_reads_apart() {
    let r = Repo::with(
        "coverage",
        "[verify]\ndetect = false\ncommands = [\"true\"]\ntimeout_s = 1\n\n[[verify.rules]]\npath = \"src/**\"\ncoverage = 50.0\ncoverage_cmd = \"sleep 2\"\n",
    );
    let (code, v) = r.verify(&["Change a"], &[]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ran"][1]["cmd"], "sleep 2", "{v}");
    assert_eq!(v["ran"][1]["timeout"], true, "{v}");
    let failure = v["failure"].as_str().unwrap();
    assert!(failure.starts_with("timed out: `sleep 2`"), "{failure}");
    assert!(failure.contains("coverage command timed out"), "{failure}");
}

/// int-k2wyh0#ac3: a check stopped at the timeout says so and names both
/// overrides; one that fails on its own does not.
#[test]
fn a_timeout_reads_apart_from_a_failing_check() {
    let r = Repo::new("stopped", "sleep 2");
    let (code, v) = r.verify(&["Change a"], &[]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(v["ran"][0]["timeout"], true, "{v}");
    let failure = v["failure"].as_str().unwrap();
    assert!(failure.starts_with("timed out: `sleep 2`"), "{failure}");
    assert!(failure.contains("after 1 s"), "{failure}");
    assert!(failure.contains("--timeout"), "{failure}");
    assert!(failure.contains("KTESIO_VERIFY_TIMEOUT_S"), "{failure}");

    let r = Repo::new("failing", "echo nope; exit 1");
    let (code, v) = r.verify(&["Change a"], &[]);
    assert_eq!(code, 1, "{v}");
    assert!(v["ran"][0].get("timeout").is_none(), "{v}");
    let failure = v["failure"].as_str().unwrap();
    assert!(!failure.contains("timed out"), "{failure}");
    assert!(!failure.contains("--timeout"), "{failure}");
}

/// int-k2wyh0#ac4: concluding a merge takes the same override.
#[test]
fn a_merge_takes_the_override() {
    let r = Repo::new("merge", "sleep 2");
    r.git(&["checkout", "-q", "--", "src/a.txt"]);
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/b.txt", "side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/c.txt", "main\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "main"]);
    r.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]);

    let (code, v) = r.verify(&["merge", "--commit"], &[]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ran"][0]["timeout"], true, "{v}");
    let (code, v) = r.verify(&["merge", "--commit", "--timeout", "60"], &[]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["pass"], true, "{v}");
    let parents = r.git(&["rev-list", "--parents", "-n", "1", "HEAD"]);
    assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
    assert!(r.read("ktesio.toml").ends_with(SETTING));
}
