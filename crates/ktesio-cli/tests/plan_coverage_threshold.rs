//! plan warns when a check runs part of a test suite whose config enforces
//! a coverage threshold (#246).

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
            std::env::temp_dir().join(format!("ktesio-plan-cov-{name}-{}", std::process::id()));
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
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-m4xkxm#ac1, int-m4xkxm#ac3: a part run of a vitest suite with
/// thresholds is planned, with a warning that names the config and the flag.
#[test]
fn a_part_run_under_a_threshold_is_planned_with_a_warning() {
    let r = Repo::new("warn");
    r.put(
        "apps/web/vitest.config.ts",
        "export default { test: { coverage: { enabled: true, thresholds: { lines: 95 } } } }\n",
    );
    let p = r.plan(json!({"tasks": [
        {"goal": "Show the used-up invitation", "files": ["apps/web/src/invite.ts"],
         "check": "cd apps/web && npx vitest run src/invite.test.ts"}
    ]}));
    assert!(p["tasks"][0]["id"].as_str().is_some(), "{p}");
    let warn = p["warn"].to_string();
    assert!(
        warn.contains("task 0: check runs part of vitest's suite, and apps/web/vitest.config.ts sets a coverage threshold"),
        "{p}"
    );
    assert!(
        warn.contains("Add --coverage.enabled=false to the check"),
        "{p}"
    );
}

/// int-m4xkxm#ac2: with coverage off in the check, no warning.
#[test]
fn coverage_off_in_the_check_is_quiet() {
    let r = Repo::new("quiet");
    r.put(
        "vitest.config.ts",
        "export default { test: { coverage: { enabled: true, thresholds: { lines: 95 } } } }\n",
    );
    let p = r.plan(json!({"tasks": [
        {"goal": "Show the used-up invitation", "files": ["src/invite.ts"],
         "check": "npx vitest run src/invite.test.ts --coverage.enabled=false"}
    ]}));
    assert!(!p["warn"].to_string().contains("coverage"), "{p}");
}
