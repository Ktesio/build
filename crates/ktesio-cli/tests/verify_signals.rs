//! A check runs in its own process group, out of reach of the terminal's
//! Ctrl-C: SIGINT, SIGTERM or SIGHUP sent to ktb, or an MCP client that
//! closes stdin, must end that group too, not leave it running.
#![cfg(unix)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo whose one check writes its process group to `pg` beside
    /// the repo, then sleeps a minute; and a change to verify.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-verify-signals-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        let o = r
            .cmd(&["init", "--host", "claude", "--json"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let check = format!("echo $$ > {}; sleep 60", r.pg_file().display());
        r.put(
            "ktesio.toml",
            &format!(
                "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\ntimeout_s = 300\n"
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
    fn pg_file(&self) -> PathBuf {
        self.dir.join("pg")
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
    fn cmd(&self, args: &[&str]) -> Command {
        self.run(env!("CARGO_BIN_EXE_ktb"), args)
    }
    /// `program` run as ktb is: in the repo, with a clean environment.
    fn run(&self, program: &str, args: &[&str]) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(program);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }
    /// The check's process group, once it has started.
    fn group(&self) -> i32 {
        let t0 = Instant::now();
        loop {
            if let Some(n) = std::fs::read_to_string(self.pg_file())
                .ok()
                .and_then(|t| t.trim().parse().ok())
            {
                return n;
            }
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "the check never started"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // A failed run leaves the sleeping check behind: end it here. A
        // test that saw the group gone took the file away first, so a
        // group id reused since then is never hit.
        if let Ok(t) = std::fs::read_to_string(self.pg_file()) {
            let _ = Command::new("kill")
                .args(["-s", "KILL", "--", &format!("-{}", t.trim())])
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Repo {
    /// The check's group is gone: Drop has nothing left to kill.
    fn settled(&self) {
        std::fs::remove_file(self.pg_file()).unwrap();
    }
}

/// Some process of group `pg` is still alive.
fn alive(pg: i32) -> bool {
    Command::new("kill")
        .args(["-0", "--", &format!("-{pg}")])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Wait up to `limit` for `child` to exit: its exit code, None when a
/// signal ended it.
fn exit_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let t0 = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code();
        }
        if t0.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            panic!("ktb did not exit within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The group is gone within `limit` of `since`.
fn gone_within(pg: i32, since: Instant, limit: Duration) {
    while alive(pg) {
        assert!(
            since.elapsed() < limit,
            "check group {pg} still running {:?} after the signal",
            since.elapsed()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// int-xnc5a1#ac1: Ctrl-C, SIGTERM or SIGHUP sent to `ktb verify` while
/// a check runs ends the check's process group within 1 s, and ktb exits
/// 128 plus the signal.
#[test]
fn a_signal_to_verify_ends_the_check_group() {
    for (name, sig) in [("INT", 2), ("TERM", 15), ("HUP", 1)] {
        let r = Repo::new(&name.to_lowercase());
        let mut ktb = r.cmd(&["verify", "Change a", "--json"]).spawn().unwrap();
        let pg = r.group();
        assert!(alive(pg));
        let sent = Instant::now();
        let ok = Command::new("kill")
            .args(["-s", name, &ktb.id().to_string()])
            .status()
            .unwrap();
        assert!(ok.success());
        let code = exit_within(&mut ktb, Duration::from_secs(10));
        gone_within(pg, sent, Duration::from_secs(1));
        r.settled();
        assert_eq!(code, Some(128 + sig), "SIG{name}");
    }
}

/// int-xnc5a1#ac1: an MCP client that closes stdin while a verify's
/// check runs ends that check's group, and the server exits as on SIGHUP.
#[test]
fn mcp_stdin_closed_ends_the_check_group() {
    let r = Repo::new("mcp");
    let mut ktb = r.cmd(&["mcp"]).stdin(Stdio::piped()).spawn().unwrap();
    let mut stdin = ktb.stdin.take().unwrap();
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"verify","arguments":{"task":"Change a"}}}"#,
    ]
    .join("\n");
    stdin.write_all(input.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    stdin.flush().unwrap();
    let pg = r.group();
    assert!(alive(pg));
    let closed = Instant::now();
    drop(stdin);
    let code = exit_within(&mut ktb, Duration::from_secs(10));
    gone_within(pg, closed, Duration::from_secs(1));
    r.settled();
    assert_eq!(code, Some(129));
}

/// int-xnc5a1#ac1: a SIGHUP that ktb was started ignoring, as under
/// `nohup`, stays ignored: verify and its check run on.
#[test]
fn an_ignored_hangup_leaves_verify_running() {
    let r = Repo::new("nohup");
    let mut ktb = r
        .run(
            "sh",
            &["-c", "trap '' HUP; exec ktb verify 'Change a' --json"],
        )
        .spawn()
        .unwrap();
    let pg = r.group();
    let ok = Command::new("kill")
        .args(["-s", "HUP", &ktb.id().to_string()])
        .status()
        .unwrap();
    assert!(ok.success());
    std::thread::sleep(Duration::from_millis(500));
    assert!(ktb.try_wait().unwrap().is_none(), "ktb ended on SIGHUP");
    assert!(alive(pg), "the check ended on SIGHUP");
    let sent = Instant::now();
    let ok = Command::new("kill")
        .args(["-s", "TERM", &ktb.id().to_string()])
        .status()
        .unwrap();
    assert!(ok.success());
    let code = exit_within(&mut ktb, Duration::from_secs(10));
    gone_within(pg, sent, Duration::from_secs(1));
    r.settled();
    assert_eq!(code, Some(143));
}
