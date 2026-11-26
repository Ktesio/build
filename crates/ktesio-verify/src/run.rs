//! Finding and running the repo's own test, type and lint commands.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::{Error, Result};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Ran {
    pub cmd: String,
    pub ok: bool,
    pub ms: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
}

/// The repo's own checks, cheapest first, from its build files.
pub fn detect_commands(root: &Path) -> Vec<String> {
    let has = |f: &str| root.join(f).exists();
    let read = |f: &str| std::fs::read_to_string(root.join(f)).unwrap_or_default();
    let mut v = Vec::new();
    if has("Cargo.toml") {
        v.push("cargo test --quiet".to_string());
    }
    if has("package.json") {
        let pkg: serde_json::Value =
            serde_json::from_str(&read("package.json")).unwrap_or_default();
        let scripts = pkg.get("scripts").and_then(|s| s.as_object());
        let run = if has("pnpm-lock.yaml") {
            "pnpm run --silent"
        } else if has("yarn.lock") {
            "yarn run"
        } else if has("bun.lockb") || has("bun.lock") {
            "bun run"
        } else {
            "npm run --silent"
        };
        if let Some(s) = scripts {
            for name in ["typecheck", "type-check", "check-types", "lint", "test"] {
                let Some(body) = s.get(name).and_then(|b| b.as_str()) else {
                    continue;
                };
                if name == "test" && body.contains("no test specified") {
                    continue;
                }
                if name.contains("type") && v.iter().any(|c: &String| c.contains("type")) {
                    continue;
                }
                v.push(format!("{run} {name}"));
            }
        }
    }
    let py = read("pyproject.toml");
    if has("pytest.ini")
        || py.contains("[tool.pytest")
        || has("conftest.py")
        || (has("tests") && (has("pyproject.toml") || has("setup.py")))
    {
        v.push("python3 -m pytest -q".into());
    } else if std::fs::read_dir(root.join("tests"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("test") && n.ends_with(".py"))
        })
    {
        // Plain unittest suites need nothing installed.
        v.push("python3 -m unittest discover -s tests -t . -q".into());
    }
    if has("ruff.toml") || has(".ruff.toml") || py.contains("[tool.ruff") {
        v.push("ruff check .".into());
    }
    if has("go.mod") {
        v.push("go vet ./...".into());
        v.push("go test ./...".into());
    }
    if has("gradlew") {
        v.push("./gradlew test -q".into());
    } else if has("pom.xml") {
        v.push("mvn -q test".into());
    }
    if v.is_empty() && has("Makefile") && read("Makefile").lines().any(|l| l.starts_with("test:")) {
        v.push("make test".into());
    }
    v
}

/// Run `cmd` through `sh` in `root`: (ok, ms, stdout and stderr together).
/// A command past its timeout is killed, with its process group, and fails.
pub fn run_cmd(root: &Path, cmd: &str, timeout_s: u64) -> Result<(bool, u64, String)> {
    let t0 = Instant::now();
    let mut c = Command::new("sh");
    c.arg("-c")
        .arg(format!("exec 2>&1; {cmd}"))
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| Error::env(format!("{cmd}: {e}")))?;
    let mut pipe = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = pipe.read_to_end(&mut b);
        b
    });
    let limit = Duration::from_secs(timeout_s.max(1));
    let mut wait = Duration::from_millis(2);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if t0.elapsed() >= limit {
            #[cfg(unix)]
            {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", "--", &format!("-{}", child.id())])
                    .stderr(Stdio::null())
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(50));
    };
    let mut text = String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned();
    let ms = t0.elapsed().as_millis() as u64;
    let ok = match status {
        Some(s) => s.success(),
        None => {
            text.push_str(&format!("\nerror: timed out after {timeout_s} s"));
            false
        }
    };
    Ok((ok, ms, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_times_out() {
        let d = std::env::temp_dir();
        let (ok, _, out) = run_cmd(&d, "echo hi; echo oops >&2", 5).unwrap();
        assert!(ok);
        assert!(out.contains("hi") && out.contains("oops"));
        assert!(!run_cmd(&d, "exit 3", 5).unwrap().0);
        let (ok, ms, out) = run_cmd(&d, "sleep 5", 1).unwrap();
        assert!(!ok && ms < 3000 && out.contains("timed out"));
    }

    #[test]
    fn detects() {
        let d = std::env::temp_dir().join(format!("ktesio-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        std::fs::write(
            d.join("package.json"),
            r#"{"scripts":{"test":"vitest run","lint":"eslint .","typecheck":"tsc"}}"#,
        )
        .unwrap();
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(
            detect_commands(&d),
            [
                "cargo test --quiet",
                "pnpm run --silent typecheck",
                "pnpm run --silent lint",
                "pnpm run --silent test"
            ]
        );
    }
}
