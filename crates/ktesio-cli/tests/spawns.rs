//! How many git processes each command starts. A `git` shim first on PATH
//! logs every call, then runs the real git; each command must start exactly
//! its cap. Over the cap fails as a regression; under it fails until the
//! change that cut the count lowers the cap here.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The git processes each command starts in the repo [`Repo::new`] makes.
/// The test fails on any other count: lower a cap in the change that makes
/// the command start fewer; never raise one without a measured reason.
const CAPS: &[(&str, usize)] = &[
    ("sync", 2),
    ("status", 2),
    ("pack", 2),
    ("recall --text", 2),
    ("recall <id>", 0),
    ("check", 3),
    ("digest", 4),
    ("plan", 5),
    ("verify", 6),
    ("verify --commit", 16),
];

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with Ktesio Build set up, one intent with two acceptance
    /// checks and one decision committed, and the index synced.
    fn new() -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-spawns-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "shim"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.write_shim();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude"], "");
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
    fn log(&self) -> PathBuf {
        self.dir.join("git.log")
    }
    /// `shim/git`: append the call to the log, then exec the real git.
    fn write_shim(&self) {
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("git"))
            .find(|p| p.is_file())
            .expect("git on PATH");
        let shim = self.dir.join("shim/git");
        std::fs::write(
            &shim,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
                self.log().display(),
                real.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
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
    /// Run `ktb ARGS --json` with the shim first on PATH, require success
    /// and return its reply.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        use std::io::Write;
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}:{}",
            self.dir.join("shim").display(),
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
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
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// Run a command and return its reply with the git calls it made.
    fn spawns(&self, args: &[&str], stdin: &str) -> (Value, Vec<String>) {
        let _ = std::fs::remove_file(self.log());
        let v = self.ok(args, stdin);
        let calls = std::fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        (v, calls)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn cap(name: &str) -> usize {
    CAPS.iter().find(|(n, _)| *n == name).unwrap().1
}

/// int-qfs6ja#ac1: status, pack, `recall --text`, `recall <id>`, sync,
/// check, digest, plan and verify each start no more git processes than
/// their cap, and a cap left above the count fails until it is lowered.
/// int-7j94kj#ac7: verify greps once for a task's two checks.
#[test]
fn commands_start_no_more_git_processes_than_their_cap() {
    let r = Repo::new();
    let intent = r.ok(
        &["record", "intent", "--title", "Add b"],
        "Why b.\n\n- ac1: b exists\n- ac2: c exists\n",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let dec = r.ok(
        &[
            "record",
            "decision",
            "--title",
            "Keep b plain",
            "--path",
            "src/a.txt",
        ],
        "b is a plain text file.\n",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "records"]);
    r.ok(&["sync"], "");

    let mut seen: Vec<(&str, Vec<String>)> = Vec::new();
    let mut count = |name, args: &[&str], stdin: &str| {
        let (v, calls) = r.spawns(args, stdin);
        seen.push((name, calls));
        v
    };
    count("sync", &["sync"], "");
    count("status", &["status"], "");
    count("pack", &["pack", "--file", "src/a.txt"], "");
    count("recall --text", &["recall", "--text", "plain text"], "");
    count("recall <id>", &["recall", &dec], "");
    count("check", &["check"], "");
    count("digest", &["digest", "--peek"], "");
    let plan = json!({"intent": intent, "tasks": [
        {"goal": "Add b", "files": ["src/b.txt", "tests/b.rs"], "check": "test -f src/b.txt",
         "acs": [format!("{intent}#ac1"), format!("{intent}#ac2")]}
    ]});
    let p = count("plan", &["plan"], &plan.to_string());
    let task = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/b.txt", "b\n");
    r.put(
        "tests/b.rs",
        &format!("/// {intent}#ac1, {intent}#ac2: b and c exist.\n#[test]\nfn b() {{}}\n"),
    );
    let v = count("verify", &["verify", &task], "");
    assert_eq!(v["pass"], true, "{v}");
    let v = count("verify --commit", &["verify", &task, "--commit"], "");
    assert_eq!(v["next"], "done", "{v}");

    // int-7j94kj#ac7: one grep finds the tests citing both checks.
    let calls = &seen.iter().find(|(n, _)| *n == "verify").unwrap().1;
    let greps = calls.iter().filter(|c| c.split(' ').any(|w| w == "grep"));
    assert_eq!(greps.count(), 1, "{calls:?}");

    // Every cap is measured, and the shim sees the git calls: a run that
    // reaches no git proves nothing.
    assert_eq!(seen.len(), CAPS.len(), "each cap has a command");
    assert!(
        !seen[0].1.is_empty(),
        "the shim logged no git call for sync"
    );
    let counts: Vec<String> = seen
        .iter()
        .map(|(n, c)| format!("{n} {}", c.len()))
        .collect();
    eprintln!("git calls: {}", counts.join(", "));
    // A count over its cap is a regression; one under it means the cap was
    // not lowered with the change that cut it, and a cap left high lets the
    // count slip back unnoticed.
    let off: Vec<String> = seen
        .iter()
        .filter(|(n, calls)| calls.len() != cap(n))
        .map(|(n, calls)| {
            let (got, max) = (calls.len(), cap(n));
            if got < max {
                format!("{n}: {got} git calls, cap {max}: lower the cap to {got}")
            } else {
                format!("{n}: {got} git calls, cap {max}:\n  {}", calls.join("\n  "))
            }
        })
        .collect();
    assert!(off.is_empty(), "{}", off.join("\n"));
}
