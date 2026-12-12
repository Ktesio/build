//! `ktb run --dry-run` at a terminal shows each planned tier without a pass
//! or fail mark. Runs `ktb` under `script`, so stdout is a terminal.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-drymarks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.git", "home", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.json(&["init", "--host", "claude"], "");
        let cfg = r.dir.join("repo/ktesio.toml");
        let mut t = std::fs::read_to_string(&cfg).unwrap();
        t.push_str("\n[index]\nmodel = \"off\"\n");
        std::fs::write(&cfg, t).unwrap();
        r
    }
    fn env(&self, c: &mut Command) {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
        );
        c.current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("TERM", "dumb")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1");
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args).arg("--json");
        self.env(&mut c);
        let mut ch = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o: Output = ch.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// What `ktb <args>` prints at a terminal.
    fn screen(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        self.env(&mut c);
        let o = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7dk60q#ac1: each planned task shows its tier with no ✗.
#[test]
fn dry_run_marks_no_attempt_failed() {
    let r = Repo::new("dry");
    let p = r.json(
        &["plan"],
        r#"{"tasks":[{"goal":"Add a fee","files":["src/a.rs"]},{"goal":"Document the fee","files":["docs/fee.md"],"depends":[0]}]}"#,
    );
    let slice = p["slice"].as_str().unwrap();
    let screen = r.screen(&["run", slice, "--dry-run"]);
    let rows: Vec<&str> = screen.lines().filter(|l| l.contains(" planned ")).collect();
    assert_eq!(rows.len(), 2, "{screen}");
    for (row, t) in rows.iter().zip(p["tasks"].as_array().unwrap()) {
        let tier = t["tier"].as_str().unwrap();
        assert!(row.contains(&format!("[{tier}]")), "{screen}");
    }
    assert!(!screen.contains('✗'), "{screen}");
}
