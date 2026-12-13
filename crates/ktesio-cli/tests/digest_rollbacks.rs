//! digest counts the commits built on each active assumption from one walk
//! of history, not one `git log` per assumption.
#![cfg(unix)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

const ASSUMPTIONS: usize = 20;
const COMMITS: usize = 2000;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-rollbacks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "apps", "shim"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.git(&["init", "-q"], None);
        r.git(&["config", "user.email", "t@example.com"], None);
        r.git(&["config", "user.name", "T"], None);
        r.git(&["symbolic-ref", "HEAD", "refs/heads/main"], None);
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str], stdin: Option<&[u8]>) {
        let mut c = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin
            .take()
            .unwrap()
            .write_all(stdin.unwrap_or(b""))
            .unwrap();
        let o = c.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    /// A git on PATH that logs each call's arguments, then runs the real one.
    fn shim(&self) -> PathBuf {
        let real = String::from_utf8(
            Command::new("sh")
                .args(["-c", "command -v git"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let log = self.dir.join("git.log");
        let git = self.dir.join("shim/git");
        std::fs::write(
            &git,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\nexec '{}' \"$@\"\n",
                log.display(),
                real.trim()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        log
    }
    fn digest(&self) -> Value {
        let path = format!(
            "{}:{}",
            self.dir.join("shim").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(["digest", "--since", "0", "--peek", "--json"])
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "digest: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn asm(i: usize) -> String {
    format!("asm-tst0{i:02}")
}

/// int-ax39nt#ac7: with 20 active assumptions over 2,000 commits, digest
/// walks history for assumption trailers once, and each count is the
/// commits whose trailer names exactly that assumption.
#[test]
fn digest_counts_rollbacks_in_one_log_pass() {
    let r = Repo::new("onepass");
    let dir = r.root().join(".ktesio/assumptions");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..ASSUMPTIONS {
        let id = asm(i);
        std::fs::write(
            dir.join(format!("{id}.md")),
            format!(
                "+++\nid = \"{id}\"\nkind = \"assumption\"\ntitle = \"Assumption {i}\"\n\
                 created = \"2026-12-12\"\nconfidence = 0.8\nleash = 50\n+++\n\nAssumed {i}.\n"
            ),
        )
        .unwrap();
    }

    // Assumption i is built on by i + 1 commits, spread through history.
    // A commit that names it twice counts once; an id it is only a prefix
    // of, or a mention that is not a trailer, does not count.
    let mut want = [0usize; ASSUMPTIONS];
    let mut plan: Vec<Vec<String>> = vec![Vec::new(); COMMITS];
    let mut k = 0;
    for (i, n) in want.iter_mut().enumerate() {
        for _ in 0..=i {
            plan[k * 7 % COMMITS].push(asm(i));
            k += 1;
            *n += 1;
        }
    }
    plan[1].extend([asm(3), asm(3)]);
    want[3] += 1;
    plan[2].push(format!("{}1", asm(1)));
    let mut stream = String::new();
    for (c, asms) in plan.iter().enumerate() {
        let mut msg = format!("work {c}\n\nsee Ktesio-Assumption: {}\n", asm(2));
        msg.push_str(&format!("\nKtesio-Task: tsk-{c:06}\n"));
        for a in asms {
            msg.push_str(&format!("Ktesio-Assumption: {a}\n"));
        }
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter T <t@example.com> {} +0000\ndata {}\n{msg}\n",
            1_700_000_000 + c,
            msg.len()
        ));
    }
    r.git(&["fast-import", "--quiet"], Some(stream.as_bytes()));

    let log = r.shim();
    let d = r.digest();
    let walks = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| l.split(' ').any(|a| a == "log") && l.contains("Ktesio-Assumption"))
        .count();
    assert_eq!(walks, 1, "git log walks for assumption trailers");

    let waiting = d["waiting"].as_array().unwrap();
    assert_eq!(waiting.len(), ASSUMPTIONS, "{d}");
    for w in waiting {
        let id = w["id"].as_str().unwrap();
        let i: usize = id["asm-tst0".len()..].parse().unwrap();
        assert_eq!(w["commits"].as_u64().unwrap() as usize, want[i], "{id}");
    }
}
