//! Finding and running the repo's own test, type and lint commands.

use std::collections::VecDeque;
use std::io::{IsTerminal, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ktesio_model::{Error, Result, Verify, signal};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Ran {
    pub cmd: String,
    /// Why verify ran it: the task's check, the repo's commands, a rule,
    /// a coverage floor or a control.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub ok: bool,
    /// It failed on the machine (a full disk, an I/O error, a killed
    /// process), not on the code.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub infra: bool,
    /// The tests its output names as failing, at most [`FAILED_MAX`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
    pub ms: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
    /// Stopped at the timeout: it did not finish, so it neither passed
    /// nor failed on its own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timeout: bool,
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
    // pytest only when the repo says so: a `tests/` folder next to a
    // pyproject.toml is just as often a Rust crate's or a custom runner's.
    let py = read("pyproject.toml");
    let tests: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("tests"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("test") && n.ends_with(".py"))
        })
        .map(|e| e.path())
        .collect();
    let imports_pytest = || {
        tests.iter().take(20).any(|p| {
            std::fs::read_to_string(p).is_ok_and(|t| {
                t.lines()
                    .any(|l| l.starts_with("import pytest") || l.starts_with("from pytest"))
            })
        })
    };
    if has("pytest.ini")
        || py.contains("[tool.pytest")
        || has("conftest.py")
        || has("tests/conftest.py")
        || read("setup.cfg").contains("[tool:pytest]")
        || read("tox.ini").contains("[pytest]")
        || (!tests.is_empty() && imports_pytest())
    {
        v.push("python3 -m pytest -q".into());
    } else if !tests.is_empty() {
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

/// The tool a failed command could not find (`sh: foo: command not found`,
/// `No module named pytest` for `python -m pytest`), if that is why it
/// failed. No attempt can fix it: headless sessions may not install.
pub fn missing_tool(cmd: &str, text: &str) -> Option<String> {
    let name = |s: &str| {
        let s = s.trim().trim_matches(|c| c == '\'' || c == '"' || c == '`');
        (!s.is_empty()
            && s.len() < 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.+/".contains(&b)))
        .then(|| s.rsplit('/').next().unwrap_or(s).to_string())
    };
    let shells = [
        "sh:",
        "bash:",
        "zsh:",
        "dash:",
        "/bin/sh:",
        "/bin/bash:",
        "/usr/bin/sh:",
        "/usr/bin/bash:",
        "make:",
        "env:",
    ];
    for l in text.lines().map(str::trim) {
        if let Some(t) = l.strip_prefix("zsh: command not found:") {
            return name(t);
        }
        if !shells.iter().any(|p| l.starts_with(p)) {
            continue;
        }
        for end in [
            ": command not found",
            ": Command not found",
            ": not found",
            ": No such file or directory",
        ] {
            if let Some(head) = l.strip_suffix(end) {
                if let Some(t) = head.rsplit(": ").next().and_then(name) {
                    if !t.starts_with("line") {
                        return Some(t);
                    }
                }
            }
        }
    }
    // `python3 -m pytest` with pytest not installed.
    let mut w = cmd.split_whitespace();
    while let Some(x) = w.next() {
        if x == "-m" {
            if let Some(m) = w.next() {
                if text.contains(&format!("No module named {m}"))
                    || text.contains(&format!("No module named '{m}'"))
                {
                    return Some(m.to_string());
                }
            }
        }
    }
    None
}

/// Failing tests named in a reply, at most.
pub const FAILED_MAX: usize = 20;

/// The tests a runner's output names as failing: cargo's `test x ... FAILED`
/// and, under `--quiet`, its `---- x stdout ----` headers; go's
/// `--- FAIL: X`; pytest's `FAILED path::x` summary lines.
pub fn failing_tests(text: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in text.lines().map(str::trim) {
        let name = if let Some(r) = l.strip_prefix("test ") {
            r.strip_suffix(" ... FAILED")
        } else if let Some(r) = l.strip_prefix("---- ") {
            r.strip_suffix(" stdout ----")
        } else if let Some(r) = l.strip_prefix("--- FAIL: ") {
            r.split_whitespace().next()
        } else if let Some(r) = l.strip_prefix("FAILED ") {
            r.split(" - ").next().filter(|n| n.contains("::"))
        } else {
            None
        };
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            if !v.iter().any(|x| x == n) && v.len() < FAILED_MAX {
                v.push(n.to_string());
            }
        }
    }
    v
}

/// What went wrong on the machine rather than in the code, if a failed
/// check's output says so, and what to do about it. Output that names
/// failing tests failed on them, whatever else it printed.
pub fn infra(text: &str) -> Option<(&'static str, &'static str)> {
    if !failing_tests(text).is_empty() {
        return None;
    }
    let has = |p: &str| text.contains(p);
    if has("No space left on device")
        || has("no space left on device")
        || has("ENOSPC")
        || has("Disk quota exceeded")
    {
        return Some(("the disk is full", "Free disk space"));
    }
    if has("Cannot allocate memory")
        || has("signal: 9, SIGKILL")
        || has("Killed: 9")
        || text.lines().any(|l| l.trim() == "Killed")
    {
        return Some((
            "the system killed a process or ran out of memory",
            "Free memory or run fewer jobs at once",
        ));
    }
    if has("Input/output error") {
        return Some(("an I/O error", "Check the disk"));
    }
    None
}

/// Why no new attempt can make a failed check pass, if its output says:
/// the machine failed (a full disk), a tool that isn't installed, or a
/// check that needs committed work (verify runs before the commit).
pub fn cannot_pass(cmd: &str, text: &str) -> Option<String> {
    if let Some((what, fix)) = infra(text) {
        return Some(format!(
            "`{cmd}` failed on the machine, not on the code: {what}. {fix}"
        ));
    }
    if let Some(tool) = missing_tool(cmd, text) {
        return Some(format!(
            "`{tool}` is not installed, and `{cmd}` needs it. Install it for this repo (mise.toml, a venv, the project toolchain) or change the check"
        ));
    }
    let t = text.to_ascii_lowercase();
    if [
        "not yet committed",
        "working tree is dirty",
        "working directory is dirty",
        "--allow-dirty",
    ]
    .iter()
    .any(|p| t.contains(p))
    {
        return Some(format!(
            "`{cmd}` needs a clean tree, and checks run before the task is committed. Allow uncommitted changes (`cargo package --allow-dirty`, say) or check it after the commit"
        ));
    }
    None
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

/// Bytes of a check's output kept from its start.
const HEAD: usize = 1 << 20;
/// Bytes kept from its end, where runners print their summary.
const TAIL: usize = 4 << 20;

/// A check's output as it arrives: at most [`HEAD`] bytes from its start
/// and [`TAIL`] from its end, and how many bytes fell between them. So
/// memory stays near 6 MiB however much a check prints.
#[derive(Default)]
struct Capped {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: u64,
}

impl Capped {
    fn push(&mut self, mut b: &[u8]) {
        if self.head.len() < HEAD {
            let n = (HEAD - self.head.len()).min(b.len());
            self.head.extend_from_slice(&b[..n]);
            b = &b[n..];
        }
        if b.is_empty() {
            return;
        }
        if self.tail.capacity() == 0 {
            // Room for the head and the marker too, so `text` never
            // reallocates.
            self.tail.reserve_exact(HEAD + TAIL + 64);
        }
        if b.len() >= TAIL {
            self.dropped += (self.tail.len() + b.len() - TAIL) as u64;
            self.tail.clear();
            b = &b[b.len() - TAIL..];
        } else {
            let over = (self.tail.len() + b.len()).saturating_sub(TAIL);
            self.tail.drain(..over);
            self.dropped += over as u64;
        }
        self.tail.extend(b);
    }

    /// The output kept, with one line saying how much was left out, cut
    /// at line ends so no line shows in part.
    fn text(self) -> String {
        let Capped {
            mut head,
            tail,
            mut dropped,
        } = self;
        if tail.is_empty() {
            return lossy(head);
        }
        let mut tail = Vec::from(tail);
        if dropped > 0 {
            if let Some(i) = head.iter().rposition(|&c| c == b'\n') {
                dropped += (head.len() - i - 1) as u64;
                head.truncate(i + 1);
            }
            // The tail's own last newline ends its last line: a tail that
            // is one long line is kept whole, its start in part.
            if let Some(i) = tail[..tail.len() - 1].iter().position(|&c| c == b'\n') {
                dropped += (i + 1) as u64;
                tail.drain(..=i);
            }
            if head.last().is_some_and(|&c| c != b'\n') {
                head.push(b'\n');
            }
            head.extend_from_slice(
                format!("[ktb: {dropped} bytes of output left out]\n").as_bytes(),
            );
        }
        tail.splice(0..0, head);
        lossy(tail)
    }
}

/// Add what the reader read to the output, unless `run_cmd` has taken it:
/// then a leftover still printing is drained and dropped, since closing
/// the pipe would end it with SIGPIPE and a passed check keeps what it
/// started. Whether the bytes were kept.
fn feed(sink: &Mutex<Option<Capped>>, b: &[u8]) -> bool {
    match sink.lock().expect("reader").as_mut() {
        Some(c) => {
            c.push(b);
            true
        }
        None => false,
    }
}

/// Bytes as text, copied only when they are not valid UTF-8.
fn lossy(v: Vec<u8>) -> String {
    String::from_utf8(v).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Run `cmd` through `sh` in `root` with `[verify]`'s environment: what
/// ran, and its stdout and stderr together, capped as [`Capped`] keeps
/// it. A command past its timeout is
/// killed, with its process group when it has its own (on Windows, its
/// whole process tree), and fails with `timeout` set. SIGINT, SIGTERM or SIGHUP while it runs, or a client
/// gone ([`signal::hang_up`]), kill it the same way and end ktb with 128
/// plus the signal: the check's own group never sees the terminal's
/// Ctrl-C, and nothing else would end it once ktb is gone. Inside `ktb
/// run` ([`signal::nested`]) it fails with an error instead, so the run
/// can settle its state first, and no outcome is recorded. A verify the
/// MCP client cancelled ([`signal::cancel`]) fails the same way, with no
/// outcome recorded: the running check is killed with its group, and a
/// later one never starts.
pub fn run_cmd(root: &Path, cmd: &str, v: &Verify) -> Result<(Ran, String)> {
    let trap = signal::Trap::set();
    let nested = signal::nested();
    match run_output_inner(root, cmd, v, false) {
        Ok(res) => {
            drop(trap);
            Ok(res)
        }
        Err(RunErr::Interrupted(sig, err)) => {
            drop(trap);
            if !nested {
                std::process::exit(signal::exit_code(sig));
            }
            Err(err)
        }
        Err(RunErr::Other(e)) => {
            drop(trap);
            Err(e)
        }
    }
}

/// A successful coverage command must report a complete final measurement.
/// The start of a capped log may contain a passing value from an earlier file.
pub(crate) fn coverage_cmd(root: &Path, cmd: &str, v: &Verify) -> Result<(Ran, String)> {
    let trap = signal::Trap::set();
    let nested = signal::nested();
    match run_output_inner(root, cmd, v, true) {
        Ok(res) => {
            drop(trap);
            Ok(res)
        }
        Err(RunErr::Interrupted(sig, err)) => {
            drop(trap);
            if !nested {
                std::process::exit(signal::exit_code(sig));
            }
            Err(err)
        }
        Err(RunErr::Other(e)) => {
            drop(trap);
            Err(e)
        }
    }
}

/// Run multiple independent verification commands concurrently, holding a
/// single [`signal::Trap`] for the batch and returning results in the exact
/// input order. On SIGINT/SIGTERM/SIGHUP or MCP cancel, every running child
/// process group is killed and reaped before returning or exiting.
pub(crate) fn run_cmds_parallel(
    root: &Path,
    cmds: &[(usize, &str)],
    v: &Verify,
) -> Result<Vec<(usize, Ran, String)>> {
    if cmds.is_empty() {
        return Ok(Vec::new());
    }
    let trap = signal::Trap::set();
    let nested = signal::nested();
    type Slot = Mutex<Option<std::result::Result<(Ran, String), RunErr>>>;
    let slots: Vec<Slot> = (0..cmds.len()).map(|_| Mutex::new(None)).collect();

    std::thread::scope(|s| {
        for (pos, &(_, cmd)) in cmds.iter().enumerate() {
            let slot = &slots[pos];
            s.spawn(move || {
                let res = run_output_inner(root, cmd, v, false);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
            });
        }
    });

    drop(trap);
    let mut out = Vec::with_capacity(cmds.len());
    let mut first_interrupted: Option<(i32, Error)> = None;
    let mut first_err: Option<Error> = None;
    for (pos, &(idx, _)) in cmds.iter().enumerate() {
        let res = slots[pos]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .expect("worker produced a result");
        match res {
            Ok((ran, text)) => out.push((idx, ran, text)),
            Err(RunErr::Interrupted(sig, err)) => {
                if first_interrupted.is_none() {
                    first_interrupted = Some((sig, err));
                }
            }
            Err(RunErr::Other(e)) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    if let Some((sig, err)) = first_interrupted {
        if !nested {
            std::process::exit(signal::exit_code(sig));
        }
        return Err(err);
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    Ok(out)
}

enum RunErr {
    Interrupted(i32, Error),
    Other(Error),
}

fn run_output_inner(
    root: &Path,
    cmd: &str,
    v: &Verify,
    coverage: bool,
) -> std::result::Result<(Ran, String), RunErr> {
    let t0 = Instant::now();
    let cancelled = || {
        // Without its own group only the shell is killed: what it started
        // lives on. Windows ends the whole tree whatever `detach` says.
        let note = if v.detach || cfg!(windows) {
            ""
        } else {
            " (detach is off: what it started may still be running)"
        };
        RunErr::Other(Error::env(format!("{cmd}: cancelled{note}")))
    };
    if signal::cancelled() {
        return Err(cancelled());
    }
    let mut c = Command::new("sh");
    c.arg("-c")
        .arg(format!("exec 2>&1; {cmd}"))
        .current_dir(root)
        .envs(&v.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if v.detach {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
    } else if std::io::stdin().is_terminal() {
        // ktb's own stdin is never handed down: under MCP it is the protocol.
        if let Ok(tty) = std::fs::File::open("/dev/tty") {
            c.stdin(tty);
        }
    }
    let mut child = c
        .spawn()
        .map_err(|e| RunErr::Other(Error::env(format!("{cmd}: {e}"))))?;
    let group = cfg!(unix) && v.detach;
    // Taken off the list before the child is reaped, so a kill from
    // another thread never reaches a group id that may be reused.
    let mut running = Some(signal::Running::new(child.id(), group));
    let mut pipe = child.stdout.take().expect("piped");
    let buf = Arc::new(Mutex::new(Some(Capped::default())));
    let sink = buf.clone();
    let reader = std::thread::spawn(move || {
        let mut chunk = vec![0u8; 64 << 10];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    feed(&sink, &chunk[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    let limit = Duration::from_secs(v.timeout_s.max(1));
    let mut wait = Duration::from_millis(2);
    // On Windows there are no groups: `kill` ends the check's whole tree
    // (`taskkill /T`), which `child.kill` alone leaves running.
    let end = |child: &mut std::process::Child| {
        if group {
            signal::kill(-(child.id() as i32), signal::SIGKILL);
        } else if cfg!(windows) {
            signal::kill(child.id() as i32, signal::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    };
    let interrupted = |sig: i32| -> RunErr {
        RunErr::Interrupted(
            sig,
            Error::env(format!("{cmd}: interrupted by {}", signal::name(sig))),
        )
    };
    let status = loop {
        if let Some(sig) = signal::caught() {
            drop(running.take());
            end(&mut child);
            return Err(interrupted(sig));
        }
        if signal::cancelled() {
            drop(running.take());
            end(&mut child);
            return Err(cancelled());
        }
        if let Some(s) = child.try_wait().map_err(|e| RunErr::Other(e.into()))? {
            break Some(s);
        }
        if t0.elapsed() >= limit {
            drop(running.take());
            end(&mut child);
            break None;
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(50));
    };
    // Nothing runs from here, so a client gone sets nothing more. One caught
    // as the check ended still ends ktb, and what the check left in its group
    // goes too.
    drop(running);
    if let Some(sig) = signal::caught() {
        end(&mut child);
        return Err(interrupted(sig));
    }
    // The check has ended and been reaped: a cancel now fails the verify,
    // and kills nothing.
    if signal::cancelled() {
        return Err(cancelled());
    }
    // Something the command started may live on and hold the pipe open (a
    // server left in the background): give the reader a moment to drain,
    // then take what was printed instead of waiting for it to exit. The
    // reader then holds 64 KiB, not the output, until the pipe closes.
    let drained = Instant::now();
    while !reader.is_finished() && drained.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(2));
    }
    let out = buf.lock().expect("reader").take().unwrap_or_default();
    let mut text = if coverage && out.dropped > 0 && status.as_ref().is_some_and(|s| s.success()) {
        // The first word in the tail may be part of a larger number.
        let mut tail = Vec::from(out.tail);
        let start = tail
            .iter()
            .position(u8::is_ascii_whitespace)
            .unwrap_or(tail.len());
        tail.drain(..start);
        lossy(tail)
    } else {
        out.text()
    };
    let ms = t0.elapsed().as_millis() as u64;
    let ok = match status {
        Some(s) => s.success(),
        None => {
            text.push_str(&format!("\nerror: timed out after {} s", v.timeout_s));
            // Windows ends the whole tree whatever `detach` says.
            if !v.detach && !cfg!(windows) {
                text.push_str(" (detach is off: what it started may still be running)");
            }
            false
        }
    };
    let ran = Ran {
        cmd: cmd.to_string(),
        ok,
        ms,
        cached: false,
        timeout: status.is_none(),
        ..Default::default()
    };
    Ok((ran, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_the_missing_tool() {
        let t = |cmd: &str, out: &str| missing_tool(cmd, out);
        assert_eq!(
            t(
                "make docs",
                "make: sphinx-build: No such file or directory\nmake: *** [html] Error 127"
            )
            .as_deref(),
            Some("sphinx-build")
        );
        assert_eq!(
            t("groff x", "sh: groff: command not found").as_deref(),
            Some("groff")
        );
        assert_eq!(
            t("groff x", "sh: 1: groff: not found").as_deref(),
            Some("groff")
        );
        assert_eq!(
            t("x", "bash: line 1: shellcheck: command not found").as_deref(),
            Some("shellcheck")
        );
        assert_eq!(
            t("x", "zsh: command not found: just").as_deref(),
            Some("just")
        );
        assert_eq!(
            t(
                "python3 -m pytest -q",
                "/usr/bin/python3: No module named pytest"
            )
            .as_deref(),
            Some("pytest")
        );
        // A failing test that mentions a missing thing is the code's problem.
        assert_eq!(t("cargo test", "assertion failed: key: not found"), None);
        assert_eq!(
            t(
                "python3 -m unittest",
                "ModuleNotFoundError: No module named 'app'"
            ),
            None
        );
        let d = std::env::temp_dir();
        let (r, out) = run_cmd(&d, "ktb-no-such-tool-xyz --version", &secs(5)).unwrap();
        assert!(!r.ok && !r.timeout);
        assert_eq!(
            missing_tool("ktb-no-such-tool-xyz --version", &out).as_deref(),
            Some("ktb-no-such-tool-xyz"),
            "{out}"
        );
    }

    /// int-280gd7#ac3: a check that needs committed work can't pass in verify.
    #[test]
    fn clean_tree_checks_cannot_pass() {
        let out = "error: 2 files in the working directory contain changes that were not yet committed into git:\n\nsrc/a.rs\n\nto proceed despite this and include the uncommitted changes, pass the `--allow-dirty` flag";
        assert!(
            cannot_pass("cargo package", out)
                .unwrap()
                .contains("needs a clean tree")
        );
        assert!(
            cannot_pass("make", "make: groff: Command not found")
                .unwrap()
                .contains("`groff` is not installed")
        );
        assert_eq!(cannot_pass("cargo test", "test a ... FAILED"), None);
    }

    /// int-mevyk9#ac3: cargo's quiet output names its failures only in
    /// the `---- x stdout ----` headers and the closing list.
    #[test]
    fn names_failing_tests_in_quiet_cargo_output() {
        let out = "
running 3 tests
.F.
failures:

---- net::binds_fixed_port stdout ----

thread 'net::binds_fixed_port' panicked at src/net.rs:9:5:
address in use

failures:
    net::binds_fixed_port

test result: FAILED. 2 passed; 1 failed; 0 ignored
";
        assert_eq!(failing_tests(out), ["net::binds_fixed_port"]);
        assert_eq!(
            failing_tests("test result: FAILED. 1 passed; 1 failed"),
            Vec::<String>::new()
        );
    }

    /// int-mevyk9#ac1: a full disk is the machine's failure; a failing test
    /// that prints the same words is the code's.
    #[test]
    fn infra_only_when_no_test_failed() {
        let ld = "error: linking with `cc` failed: exit status: 1\n  = note: ld: write() failed: No space left on device";
        assert_eq!(infra(ld).map(|x| x.0), Some("the disk is full"));
        assert!(infra("sh: line 1: 4242 Killed: 9  cargo test").is_some());
        assert!(infra("compiling\nKilled\n").is_some());
        let test = "---- quota::reports_full_disk stdout ----\nexpected: No space left on device\n";
        assert_eq!(infra(test), None);
        assert_eq!(infra("test result: FAILED. 0 passed; 1 failed"), None);
    }

    fn secs(timeout_s: u64) -> Verify {
        Verify {
            timeout_s,
            ..Default::default()
        }
    }

    #[test]
    fn runs_and_times_out() {
        let d = std::env::temp_dir();
        let (r, out) = run_cmd(&d, "echo hi; echo oops >&2", &secs(5)).unwrap();
        assert!(r.ok && !r.timeout);
        assert!(out.contains("hi") && out.contains("oops"));
        let (r, _) = run_cmd(&d, "exit 3", &secs(5)).unwrap();
        assert!(!r.ok && !r.timeout);
        let (r, out) = run_cmd(&d, "sleep 5", &secs(1)).unwrap();
        assert!(!r.ok && r.timeout && r.ms < 3000 && out.contains("timed out"));
    }

    /// int-xnc5a1#ac7: a check that prints hundreds of megabytes keeps
    /// about 5 MiB of it, the head and the tail, and says what it left out.
    #[test]
    fn huge_output_keeps_its_head_and_tail() {
        let d = std::env::temp_dir();
        let cmd = "echo first; yes | head -c 200000000; echo last";
        let (r, out) = run_cmd(&d, cmd, &secs(120)).unwrap();
        assert!(r.ok, "{}", r.ms);
        assert!(out.len() <= (5 << 20) + 64, "{} bytes kept", out.len());
        assert!(out.starts_with("first\ny\ny\n"), "{}", &out[..20]);
        assert!(out.ends_with("y\ny\nlast\n"), "{}", &out[out.len() - 20..]);
        assert!(
            out.lines()
                .any(|l| l.starts_with("[ktb: ") && l.ends_with(" bytes of output left out]")),
            "no marker"
        );
    }

    /// int-xnc5a1#ac7: the cap keeps whole lines from both ends, counts
    /// every byte it leaves out, and keeps output under it whole.
    #[test]
    fn capped_output_counts_what_it_leaves_out() {
        let lines = 1_200_000usize;
        let all: Vec<u8> = (0..lines)
            .flat_map(|i| format!("{i:08}\n").into_bytes())
            .collect();
        let mut c = Capped::default();
        for part in all.chunks(7777) {
            c.push(part);
        }
        let text = c.text();
        assert!(text.len() <= HEAD + TAIL + 64, "{}", text.len());
        let got: Vec<&str> = text.lines().collect();
        assert_eq!(got[0], "00000000");
        assert_eq!(*got.last().unwrap(), format!("{:08}", lines - 1));
        let at = got.iter().position(|l| l.starts_with("[ktb: ")).unwrap();
        let dropped: usize = got[at]
            .strip_prefix("[ktb: ")
            .and_then(|r| r.strip_suffix(" bytes of output left out]"))
            .unwrap()
            .parse()
            .unwrap();
        // Whole lines on both sides, and the gap between them is exactly
        // what the marker says.
        assert!(got.iter().all(|l| l.len() == 8 || l.starts_with("[ktb: ")));
        let (first, next): (usize, usize) =
            (got[at - 1].parse().unwrap(), got[at + 1].parse().unwrap());
        assert_eq!(dropped, (next - first - 1) * 9);
        assert_eq!(text.len() - got[at].len() - 1 + dropped, all.len());

        let mut small = Capped::default();
        small.push(b"one\n");
        small.push(&[b'x'; HEAD]);
        small.push("\u{e9}".as_bytes());
        let text = small.text();
        assert_eq!(text.len(), HEAD + 6);
        assert!(text.starts_with("one\nx") && text.ends_with("x\u{e9}"));

        // A tail that is one long line ending in a newline (a JSON report)
        // keeps its end instead of ending at the marker.
        let mut long = Capped::default();
        long.push(&all[..HEAD]);
        long.push(&vec![b'a'; TAIL + (2 << 20)]);
        long.push(b"\n");
        let text = long.text();
        assert!(text.ends_with("aaaa\n"), "{}", &text[text.len() - 60..]);
        // Whole head lines, the marker, and the tail whole.
        let marker = text.lines().nth(HEAD / 9).unwrap();
        assert!(marker.starts_with("[ktb: "), "{marker}");
        assert_eq!(text.len(), HEAD / 9 * 9 + marker.len() + 1 + TAIL);
    }

    /// int-xnc5a1#ac7: once `run_cmd` takes the output, what a leftover
    /// background process still prints is dropped, so the reader holds
    /// nothing but its chunk however long that process prints.
    #[test]
    fn output_taken_keeps_nothing_after() {
        let sink = Mutex::new(Some(Capped::default()));
        assert!(feed(&sink, b"done\n"));
        let out = sink.lock().unwrap().take().unwrap();
        for _ in 0..1000 {
            assert!(!feed(&sink, &[b'x'; 64 << 10]));
        }
        assert!(sink.lock().unwrap().is_none());
        assert_eq!(out.text(), "done\n");
    }

    /// int-e4tm0h#ac3: `[verify] env` reaches the command, and `detach`
    /// decides whether it leads its own process group.
    #[test]
    fn settings_shape_the_command_environment() {
        let d = std::env::temp_dir();
        let mut v = secs(5);
        v.env.insert("KTB_SETTING".into(), "on".into());
        let (r, out) = run_cmd(&d, "echo $KTB_SETTING", &v).unwrap();
        assert!(r.ok && out.trim() == "on", "{out}");
        #[cfg(unix)]
        {
            let own_group = r#"test "$(ps -o pgid= -p $$ | tr -d ' ')" = "$$""#;
            assert!(run_cmd(&d, own_group, &v).unwrap().0.ok);
            v.detach = false;
            assert!(!run_cmd(&d, own_group, &v).unwrap().0.ok);
        }
        #[cfg(not(unix))]
        {
            v.detach = false;
        }
        // int-asf52b#ac15: a child left running with the pipe open doesn't
        // hold verify up. 15 s is ample for a loaded runner, and a verify
        // that waited for the child would take 30.
        let t0 = Instant::now();
        let (r, out) = run_cmd(&d, "echo up; sleep 30 & exit 0", &secs(60)).unwrap();
        let took = t0.elapsed();
        assert!(r.ok && out.contains("up"), "{out}");
        assert!(took < Duration::from_secs(15), "took {took:?}");
        // Not detached, a timeout still returns, with what was printed.
        v.timeout_s = 1;
        let (r, out) = run_cmd(&d, "echo started; sleep 5 & wait", &v).unwrap();
        assert!(!r.ok && r.timeout && r.ms < 3000, "{}", r.ms);
        assert!(
            out.contains("started") && out.contains("timed out"),
            "{out}"
        );
    }

    #[test]
    fn cargo_scope_follows_dependents() {
        let d = std::env::temp_dir().join(format!("ktesio-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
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
    }

    /// int-35atjd#ac2: pytest only when the repo configures or imports it.
    #[test]
    fn pytest_only_when_configured() {
        let d = std::env::temp_dir().join(format!("ktesio-pytest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join("tests")).unwrap();
        // A Rust crate with a pyproject for its scripts, and a custom runner.
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        std::fs::write(d.join("tests/runtests.py"), "").unwrap();
        assert_eq!(detect_commands(&d), ["cargo test --quiet"]);
        std::fs::remove_file(d.join("Cargo.toml")).unwrap();
        std::fs::write(d.join("tests/test_a.py"), "import unittest\n").unwrap();
        assert_eq!(
            detect_commands(&d),
            ["python3 -m unittest discover -s tests -t . -q"]
        );
        std::fs::write(d.join("tests/test_a.py"), "import pytest\n").unwrap();
        assert_eq!(detect_commands(&d), ["python3 -m pytest -q"]);
        std::fs::write(d.join("tests/test_a.py"), "").unwrap();
        std::fs::write(d.join("pyproject.toml"), "[tool.pytest.ini_options]\n").unwrap();
        assert_eq!(detect_commands(&d), ["python3 -m pytest -q"]);
    }

    #[test]
    fn detects() {
        let d = std::env::temp_dir().join(format!("ktesio-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let _rm = Rm(d.clone());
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
