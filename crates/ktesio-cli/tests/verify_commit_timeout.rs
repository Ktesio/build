//! A commit hook that never ends costs `[verify] commit_timeout_s`, not the
//! session: verify's commit and a revert's are stopped at the limit, the
//! index is put back, and the MCP server answers the next call.

#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Longer than any stopped commit takes here, far shorter than the hooks'
/// `sleep 600`: a ktb still running then is killed and the test fails.
const DEADLINE: Duration = Duration::from_secs(60);

struct Repo {
    dir: PathBuf,
}

/// What a ktb run printed, and whether it succeeded.
struct Ran {
    ok: bool,
    stdout: String,
    stderr: String,
    took: Duration,
}

impl Repo {
    /// A git repo whose commits may take 2 s, and a change to verify.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-commit-timeout-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        let o = r.run(&["init", "--host", "claude", "--json"], "");
        assert!(o.ok, "{}", o.stderr);
        // No vectors are needed here, and no test may fetch a model.
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\ncommit_timeout_s = 2\n",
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
    /// Run ktb with `stdin`, its output in files: a hook's child that
    /// holds an inherited pipe can't hang the test. Killed at [`DEADLINE`].
    fn run(&self, args: &[&str], stdin: &str) -> Ran {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let (out, err) = (self.dir.join("stdout"), self.dir.join("stderr"));
        let t0 = Instant::now();
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(std::fs::File::create(&out).unwrap())
            .stderr(std::fs::File::create(&err).unwrap())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if t0.elapsed() > DEADLINE {
                let _ = child.kill();
                let _ = child.wait();
                panic!("ktb {args:?} still running after {DEADLINE:?}");
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        Ran {
            ok: status.success(),
            stdout: std::fs::read_to_string(&out).unwrap_or_default(),
            stderr: std::fs::read_to_string(&err).unwrap_or_default(),
            took: t0.elapsed(),
        }
    }
    /// A `name` hook that writes its pid to `.git/<name>.pid` and sleeps
    /// for 10 minutes: the pid file's path.
    fn hang(&self, name: &str) -> PathBuf {
        self.hang_after(name, "")
    }
    /// [`Repo::hang`], running the shell line `pre` first.
    fn hang_after(&self, name: &str, pre: &str) -> PathBuf {
        let hook = self.root().join(".git/hooks").join(name);
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        let pid = self.root().join(format!(".git/{name}.pid"));
        std::fs::write(
            &hook,
            format!(
                "#!/bin/sh\necho $$ > '{}'\n{pre}\nexec sleep 600\n",
                pid.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        pid
    }
    /// Plan `tasks` (JSON) and return the slice and task ids.
    fn plan(&self, tasks: &str) -> (String, Vec<String>) {
        let f = self.dir.join("plan.json");
        std::fs::write(&f, format!("{{\"tasks\": {tasks}}}")).unwrap();
        let o = self.run(&["plan", "--file", &f.display().to_string(), "--json"], "");
        assert!(o.ok, "{}", o.stderr);
        let v: Value = serde_json::from_str(&o.stdout).unwrap();
        let ids = v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        (v["slice"].as_str().unwrap().to_string(), ids)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // A hook a failed test left sleeping.
        for f in ["pre-commit", "post-commit"] {
            if let Ok(pid) = std::fs::read_to_string(self.root().join(format!(".git/{f}.pid"))) {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", pid.trim()])
                    .stderr(Stdio::null())
                    .status();
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Whether the hook whose pid `file` holds is gone, given a moment.
fn ended(file: &Path) -> bool {
    let pid = std::fs::read_to_string(file).unwrap();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) {
        let alive = Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// int-7j94kj#ac3: a pre-commit hook that sleeps for 10 minutes is stopped
/// at `commit_timeout_s` (2 s here). The MCP `verify` errors naming the
/// setting, the hook is gone, nothing is committed or left staged, and the
/// server answers the `status` call sent after it.
#[test]
fn a_hung_commit_hook_is_stopped_and_the_server_answers() {
    let r = Repo::new("pre");
    let pid = r.hang("pre-commit");
    let call = |id: u32, name: &str, args: Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": name, "arguments": args}})
        .to_string()
    };
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        call(2, "verify", json!({"task": "Change a", "commit": true})),
        call(3, "status", json!({})),
    ]
    .join("\n");
    let o = r.run(&["mcp"], &input);
    assert!(o.ok, "{}", o.stderr);
    assert!(o.took < Duration::from_secs(30), "took {:?}", o.took);
    let replies: Vec<Value> = o
        .stdout
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let reply = |id: u32| {
        replies
            .iter()
            .find(|v| v["id"] == id)
            .unwrap_or_else(|| panic!("no reply {id}: {}", o.stdout))
    };
    let verify = reply(2);
    assert_eq!(verify["result"]["isError"], true, "{verify}");
    let text = verify["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("commit_timeout_s") && text.contains("stopped after 2 s"),
        "{text}"
    );
    let status = reply(3);
    assert!(status["result"]["isError"] != true, "{status}");
    assert!(ended(&pid), "the hook still runs");
    assert!(!r.root().join(".git/index.lock").exists());
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(r.git(&["diff", "--name-only"]), "src/a.txt\n");
    assert_eq!(r.git(&["log", "--format=%s"]), "start\n");
}

/// int-7j94kj#ac3: a pre-commit hook that ignores SIGTERM outlives git,
/// which dies on it at once. It is killed with git's process group all the
/// same, and the index is put back.
#[test]
fn a_hook_that_ignores_sigterm_is_killed_too() {
    let r = Repo::new("trap");
    let pid = r.hang_after("pre-commit", "trap '' TERM");
    let o = r.run(&["verify", "Change a", "--commit", "--json"], "");
    assert!(!o.ok, "{}", o.stdout);
    assert!(o.stderr.contains("commit_timeout_s"), "{}", o.stderr);
    assert!(ended(&pid), "the hook still runs");
    assert!(!r.root().join(".git/index.lock").exists());
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(r.git(&["log", "--format=%s"]), "start\n");
}

/// int-7j94kj#ac3: a post-commit hook that hangs runs after the commit is
/// made. Stopping it at the limit does not undo the commit: verify passes
/// with HEAD's sha and says the hook was stopped.
#[test]
fn a_hung_post_commit_hook_keeps_the_commit() {
    let r = Repo::new("post");
    let pid = r.hang("post-commit");
    let o = r.run(&["verify", "Change a", "--commit", "--json"], "");
    assert!(o.ok, "{} {}", o.stdout, o.stderr);
    let v: Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(
        v["sha"].as_str().unwrap(),
        r.git(&["rev-parse", "HEAD"]).trim(),
        "{v}"
    );
    assert!(v["flags"].to_string().contains("post-commit"), "{v}");
    assert!(ended(&pid), "the hook still runs");
    assert_eq!(r.git(&["status", "--porcelain", "--", "src"]), "");
}

/// int-7j94kj#ac3: `plan --close SLICE --revert SHA` stops a revert commit
/// whose hook hangs at the same limit, names the setting and leaves HEAD,
/// the index and the tree as they were.
#[test]
fn a_hung_hook_on_a_revert_commit_is_stopped() {
    let r = Repo::new("revert");
    let (slice, t) = r.plan(r#"[{"goal": "Change a", "files": ["src/a.txt"]}]"#);
    let o = r.run(&["verify", &t[0], "--commit", "--json"], "");
    assert!(o.ok, "{} {}", o.stdout, o.stderr);
    let sha = r.git(&["rev-parse", "HEAD"]).trim().to_string();
    let pid = r.hang("pre-commit");
    let o = r.run(&["plan", "--close", &slice, "--revert", &sha, "--json"], "");
    assert!(!o.ok, "{}", o.stdout);
    assert!(
        o.stderr.contains("commit_timeout_s") && o.stderr.contains("nothing was reverted"),
        "{}",
        o.stderr
    );
    assert!(ended(&pid), "the hook still runs");
    assert_eq!(r.git(&["rev-parse", "HEAD"]).trim(), sha);
    assert_eq!(
        r.git(&["status", "--porcelain", "--untracked-files=no"]),
        ""
    );
}
