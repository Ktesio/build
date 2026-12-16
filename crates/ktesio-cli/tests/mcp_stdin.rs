//! `ktb mcp` outlives bad input: a line that is not UTF-8, or too long,
//! gets an error reply, and only the end of stdin ends the session. Driven
//! over stdio as a host does.
#![cfg(unix)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How long a reply that should come may take on a loaded CI runner.
const PATIENCE: Duration = Duration::from_secs(60);

/// A repo whose one check says it started, waits for `go`, then says it
/// ended: both files are beside the repo.
struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-mcp-stdin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        let check =
            "echo $$ > ../started; while [ ! -f ../go ]; do sleep 0.1; done; echo > ../ended";
        std::fs::write(
            r.dir.join("repo/ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\ntimeout_s = 300\n"),
        )
        .unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &[
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "start",
            ],
        ] {
            let o = Command::new("git")
                .args(args)
                .current_dir(r.dir.join("repo"))
                .output()
                .unwrap();
            assert!(o.status.success(), "git {args:?}");
        }
        std::fs::write(r.dir.join("repo/a.txt"), "changed\n").unwrap();
        r
    }
    fn wait_for(&self, file: &str) {
        let t0 = Instant::now();
        while !self.dir.join(file).exists() {
            assert!(t0.elapsed() < PATIENCE, "no {file}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // Lets a check a failed test left behind end by itself.
        let _ = std::fs::write(self.dir.join("go"), "");
        if let Ok(pg) = std::fs::read_to_string(self.dir.join("started")) {
            let _ = Command::new("kill")
                .args(["-s", "KILL", "--", &format!("-{}", pg.trim())])
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A running `ktb mcp`, killed when the test ends, failing or not.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Mcp {
    fn start(r: &Repo) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .arg("mcp")
            .current_dir(r.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", r.dir.join("home"))
            .env("KTESIO_HOME", r.dir.join("home"))
            .env("KTESIO_APPS_DIR", &r.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Mcp {
            child,
            stdin,
            lines,
        }
    }
    fn raw(&mut self, bytes: &[u8]) {
        self.stdin.write_all(bytes).unwrap();
        self.stdin.flush().unwrap();
    }
    fn send(&mut self, v: Value) {
        self.raw(format!("{v}\n").as_bytes());
    }
    fn next(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .expect("ktb mcp replies and stays up");
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ping(id: i64) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"ping"})
}

/// int-755psf#ac1: bad UTF-8, as garbage or inside a JSON string, is
/// answered with -32700 and the session goes on, with the check of a
/// verify in progress still running to its end.
#[test]
fn bad_utf8_gets_a_parse_error_and_the_session_goes_on() {
    let r = Repo::new("utf8");
    let mut m = Mcp::start(&r);
    m.send(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"verify","arguments":{"task":"Change a"}}}));
    r.wait_for("started");
    m.raw(b"\xff\xfe garbage\n");
    m.raw(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\",\"params\":{\"x\":\"\xe2\x82\"}}\n");
    m.send(ping(3));
    for _ in 0..2 {
        let v = m.next();
        assert_eq!(v["error"]["code"], -32700, "{v}");
        assert!(v["id"].is_null(), "{v}");
    }
    assert_eq!(m.next()["id"], 3);
    std::fs::write(r.dir.join("go"), "").unwrap();
    let v = m.next();
    assert_eq!(v["id"], 1, "{v}");
    let text = v["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("\"ok\":true"), "the check passed: {text}");
    assert!(r.dir.join("ended").exists(), "the check ran to its end");
}

/// int-755psf#ac2: a line over 8 MiB is answered with -32600 and skipped,
/// and one just under it is served.
#[test]
fn a_line_over_the_cap_is_refused_and_skipped() {
    let r = Repo::new("cap");
    let mut m = Mcp::start(&r);
    let padded = |id: i64, len: usize| {
        let mut l = ping(id).to_string().into_bytes();
        l.resize(len, b' ');
        l.push(b'\n');
        l
    };
    m.raw(&padded(1, 8 << 20));
    assert_eq!(m.next()["id"], 1, "8 MiB is served");
    m.raw(&padded(2, (8 << 20) + 1));
    m.raw(&padded(3, 9 << 20));
    m.send(ping(4));
    for _ in 0..2 {
        let v = m.next();
        assert_eq!(v["error"]["code"], -32600, "{v}");
        assert!(v["id"].is_null(), "{v}");
    }
    assert_eq!(m.next()["id"], 4);
}
