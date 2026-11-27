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

/// What a Cargo test run must cover for a set of changed files.
#[derive(Debug, PartialEq)]
pub enum CargoScope {
    /// The whole workspace (a root manifest, lockfile or toolchain changed).
    Full,
    /// No crate changed (docs, scripts, records): nothing for Cargo to test.
    Skip,
    /// These packages, plus every workspace crate that depends on them.
    Packages(Vec<String>),
}

struct Crate {
    name: String,
    dir: String,
    /// Workspace crates this one depends on, by directory.
    deps: Vec<String>,
}

fn rel_dir(root: &Path, p: &Path) -> String {
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let r = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    c.strip_prefix(&r)
        .map(|x| x.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

fn crates(root: &Path) -> Vec<Crate> {
    let root_toml: toml::Table = std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or_default();
    let ws_deps = root_toml
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table())
        .cloned()
        .unwrap_or_default();
    let mut manifests = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        if d.join("Cargo.toml").is_file() && d != root {
            manifests.push(d.clone());
        }
        if depth >= 4 {
            continue;
        }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = e.file_name();
            let n = name.to_string_lossy();
            if n.starts_with('.') || matches!(n.as_ref(), "target" | "node_modules") {
                continue;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((e.path(), depth + 1));
            }
        }
    }
    let mut out = Vec::new();
    for m in manifests {
        let Some(t) = std::fs::read_to_string(m.join("Cargo.toml"))
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
        else {
            continue;
        };
        let Some(name) = t
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
        else {
            continue;
        };
        let mut deps = Vec::new();
        for sect in ["dependencies", "dev-dependencies", "build-dependencies"] {
            for (k, v) in t.get(sect).and_then(|d| d.as_table()).into_iter().flatten() {
                let path = match v.get("path").and_then(|p| p.as_str()) {
                    Some(p) => Some(m.join(p)),
                    None if v.get("workspace").and_then(|w| w.as_bool()) == Some(true) => ws_deps
                        .get(k)
                        .and_then(|d| d.get("path"))
                        .and_then(|p| p.as_str())
                        .map(|p| root.join(p)),
                    None => None,
                };
                if let Some(p) = path {
                    deps.push(rel_dir(root, &p));
                }
            }
        }
        out.push(Crate {
            name: name.to_string(),
            dir: rel_dir(root, &m),
            deps,
        });
    }
    out
}

/// Which crates a change touches in a Cargo workspace, with their
/// dependents. A single-crate repo always runs in full.
pub fn cargo_scope(root: &Path, files: &[String]) -> CargoScope {
    let cs = crates(root);
    if cs.is_empty() {
        return CargoScope::Full;
    }
    let mut hit: Vec<usize> = Vec::new();
    for f in files.iter().filter(|f| !f.starts_with(".ktesio/")) {
        let owner = cs
            .iter()
            .enumerate()
            .filter(|(_, c)| f.starts_with(&format!("{}/", c.dir)))
            .max_by_key(|(_, c)| c.dir.len())
            .map(|(i, _)| i);
        match owner {
            Some(i) if hit.contains(&i) => {}
            Some(i) => hit.push(i),
            None => {
                let top = f.split('/').next().unwrap_or("");
                if matches!(
                    f.as_str(),
                    "Cargo.toml"
                        | "Cargo.lock"
                        | "rust-toolchain"
                        | "rust-toolchain.toml"
                        | "build.rs"
                ) || top == ".cargo"
                    || f.ends_with(".rs")
                {
                    return CargoScope::Full;
                }
            }
        }
    }
    if hit.is_empty() {
        return CargoScope::Skip;
    }
    // Dependents, transitively.
    let mut i = 0;
    while i < hit.len() {
        let dir = cs[hit[i]].dir.clone();
        for (j, c) in cs.iter().enumerate() {
            if c.deps.contains(&dir) && !hit.contains(&j) {
                hit.push(j);
            }
        }
        i += 1;
    }
    if hit.len() == cs.len() {
        return CargoScope::Full;
    }
    let mut names: Vec<String> = hit.iter().map(|i| cs[*i].name.clone()).collect();
    names.sort();
    CargoScope::Packages(names)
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
    fn cargo_scope_follows_dependents() {
        let d = std::env::temp_dir().join(format!("ktesio-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let w = |p: &str, t: &str| {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        w(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.dependencies]\ncore = { path = \"crates/core\" }\n",
        );
        w("crates/core/Cargo.toml", "[package]\nname = \"core\"\n");
        w(
            "crates/engine/Cargo.toml",
            "[package]\nname = \"engine\"\n[dependencies]\ncore.workspace = true\n",
        );
        w(
            "crates/cli/Cargo.toml",
            "[package]\nname = \"cli\"\n[dependencies]\nengine = { path = \"../engine\" }\n",
        );
        w(
            "crates/docs-only/Cargo.toml",
            "[package]\nname = \"docs-only\"\n",
        );
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            cargo_scope(&d, &f(&["crates/engine/src/lib.rs"])),
            CargoScope::Packages(vec!["cli".into(), "engine".into()])
        );
        assert_eq!(
            cargo_scope(&d, &f(&["docs/guide.md", "CHANGELOG.md"])),
            CargoScope::Skip
        );
        assert_eq!(cargo_scope(&d, &f(&["Cargo.lock"])), CargoScope::Full);
        // Several files in one crate name it once, and a crate's files plus
        // its dependents' files do not read as the whole workspace.
        assert_eq!(
            cargo_scope(
                &d,
                &f(&[
                    "crates/engine/src/a.rs",
                    "crates/engine/src/b.rs",
                    "crates/cli/src/main.rs"
                ])
            ),
            CargoScope::Packages(vec!["cli".into(), "engine".into()])
        );
        // core is used by engine, and so by cli: all but docs-only.
        assert_eq!(
            cargo_scope(&d, &f(&["crates/core/src/lib.rs"])),
            CargoScope::Packages(vec!["cli".into(), "core".into(), "engine".into()])
        );
        let _ = std::fs::remove_dir_all(&d);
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
