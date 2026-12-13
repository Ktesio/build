//! A goal run and `ktb run --answer` probes started together share the
//! run state without "database is locked".

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Stand-in host: a goal session reports more tokens than the cap, then
/// waits a little so the cap question is open while the probes run.
const FAKE: &str = r#"#!/bin/sh
cat > /dev/null
echo "ktesio-usage: 1000 0.5"
sleep 2
echo "built $KTESIO_INTENT"
"#;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-busy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let bin = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let r = Repo { dir, path };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(r.dir.join("fake.sh"), FAKE).unwrap();
        std::fs::write(r.root().join("README.md"), "# app\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let o = r.run(&["init", "--host", "claude"], "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let cfg = r.root().join("ktesio.toml");
        let mut t = std::fs::read_to_string(&cfg).unwrap();
        t.push_str(&format!(
            "\n[index]\nmodel = \"off\"\n\n[run]\ncmd = \"sh {}\"\nsession_s = 60\n",
            r.dir.join("fake.sh").display()
        ));
        std::fs::write(&cfg, t).unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", &self.path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut ch = self.cmd(args).spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        ch.wait_with_output().unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn locked(o: &Output) -> bool {
    String::from_utf8_lossy(&o.stderr).contains("database is locked")
}

/// int-arhy45#ac1: a goal run started while `ktb run --answer probe` runs
/// every 100 ms neither fails nor makes a probe fail on a locked database.
#[test]
fn goal_run_survives_answer_probes_at_startup() {
    for round in 0..3 {
        let r = Repo::new(&format!("probe{round}"));
        let o = r.run(
            &["record", "intent", "--title", "Export CSV"],
            "Why.\nac1: a file\n",
        );
        let v: serde_json::Value = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)));
        let g = v["id"].as_str().unwrap().to_string();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "shape"]);

        let mut goal = r
            .cmd(&["run", "--intent", &g, "--max-tokens", "100"])
            .spawn()
            .unwrap();
        drop(goal.stdin.take());
        let t0 = Instant::now();
        while goal.try_wait().unwrap().is_none() {
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "goal run never ended"
            );
            let p = r.run(&["run", "--answer", "probe"], "");
            assert!(!locked(&p), "probe: {}", String::from_utf8_lossy(&p.stderr));
            // Once it asks, end it.
            if String::from_utf8_lossy(&p.stderr).contains("is asking") {
                r.run(&["run", "--answer", "kill"], "");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let out = goal.wait_with_output().unwrap();
        assert!(
            !locked(&out),
            "goal run: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
