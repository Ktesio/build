//! `ktb init` at a terminal asks about user-level files only when it would
//! change one. Runs `ktb` under `script`, so stdin and stdout are a terminal.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ASK: &str = "[y/N] ";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-ask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.git", "home/.codex", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    fn profile(&self, tier: &str) -> PathBuf {
        self.dir.join(format!("home/.codex/ktb-{tier}.config.toml"))
    }
    /// `ktb <args>` at a terminal. If it asks, `answer` is typed; returns
    /// what it printed.
    fn tty(&self, args: &[&str], answer: &str) -> String {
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
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = {
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stdout.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    seen.lock().unwrap().extend_from_slice(&buf[..n]);
                }
            })
        };
        // Type the answer only once the question is on the screen (a pty can
        // drop early input); keep stdin open until ktb ends.
        let t0 = Instant::now();
        let mut sent = false;
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if t0.elapsed() > Duration::from_secs(30) {
                let _ = child.kill();
                panic!("ktb {args:?} hung");
            }
            if !sent && String::from_utf8_lossy(&seen.lock().unwrap()).ends_with(ASK) {
                stdin.write_all(answer.as_bytes()).unwrap();
                stdin.flush().unwrap();
                sent = true;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        drop(stdin);
        reader.join().unwrap();
        let text = String::from_utf8_lossy(&seen.lock().unwrap()).replace('\r', "");
        assert!(status.success(), "{args:?}: {text}");
        text
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-cmj2qq#ac1, int-cmj2qq#ac2, int-cmj2qq#ac3: the first run asks and writes the
/// profiles; a run with nothing to change does not ask; one changed
/// profile is asked about in the singular.
#[test]
fn init_asks_only_when_a_profile_would_change() {
    let r = Repo::new("codex");
    let first = r.tty(&["init", "--host", "codex"], "y\n");
    assert!(first.contains("3 tier profiles in"), "{first}");
    assert!(r.profile("balanced").is_file(), "{first}");

    let again = r.tty(&["init", "--host", "codex"], "n\n");
    assert!(!again.contains(ASK.trim()), "{again}");

    std::fs::write(r.profile("deep"), "# mine\n").unwrap();
    let one = r.tty(&["init", "--host", "codex"], "n\n");
    assert!(one.contains("1 tier profile in"), "{one}");
    assert_eq!(
        std::fs::read_to_string(r.profile("deep")).unwrap(),
        "# mine\n"
    );
}
