//! `ktb record` refuses a title that does not fit instead of cutting it and
//! opening the body with the rest (#273, #269).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A folder with `ktesio.toml` and an empty `.ktesio/`: all `record`
    /// needs.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-long-title-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // `record` may refuse before it reads stdin.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// Every record file under `.ktesio/`.
    fn records(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut dirs = vec![self.root().join(".ktesio")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "md") {
                    out.push(p);
                }
            }
        }
        out
    }
    /// One `tools/call` of `record` over `ktb mcp`: the reply's `result`.
    fn mcp_record(&self, args: Value) -> Value {
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "record", "arguments": args}});
        let o = self.run(&["mcp"], &format!("{init}\n{call}\n"));
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["id"] == 2)
            .unwrap_or_else(|| panic!("no reply: {}", String::from_utf8_lossy(&o.stderr)))["result"]
            .clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The title from the report: 131 bytes.
const LONG: &str = "Deferred: a very long title that goes on and on describing the records PR, the control plane Memory row and the purge drill mirror)";

/// int-d188gs#ac1: a title over 120 bytes is refused with a usage error
/// that names the limit, and nothing is written.
#[test]
fn a_long_title_is_refused_and_nothing_is_written() {
    let r = Repo::new("cli");
    assert!(LONG.len() > 120);
    let o = r.run(
        &["record", "intent", "--title", LONG, "--json"],
        "Problem: body text.\n",
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(
        err.contains(&format!("{} bytes", LONG.len())) && err.contains("120"),
        "{err}"
    );
    assert!(r.records().is_empty(), "{:?}", r.records());
}

/// int-d188gs#ac2: a title of more than one line is refused the same way.
#[test]
fn a_title_of_two_lines_is_refused() {
    let r = Repo::new("lines");
    let o = r.run(
        &[
            "record",
            "decision",
            "--title",
            "First line\nsecond line",
            "--json",
        ],
        "Why.\n",
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(err.contains("one line") && err.contains("120"), "{err}");
    assert!(r.records().is_empty(), "{:?}", r.records());
}

/// int-d188gs#ac3: the `record` MCP entry refuses both alike.
#[test]
fn the_mcp_entry_refuses_alike() {
    let r = Repo::new("mcp");
    for title in [LONG, "First line\nsecond line"] {
        let v = r.mcp_record(json!({"kind": "intent", "title": title, "body": "Body."}));
        let text = v["content"][0]["text"].as_str().unwrap_or("");
        assert_eq!(v["isError"], json!(true), "{v}");
        assert!(text.contains("120"), "{v}");
    }
    assert!(r.records().is_empty(), "{:?}", r.records());
}

/// int-d188gs#ac4: a title of exactly 120 bytes is written whole, the body
/// is the body given, and the reply has no `moved`.
#[test]
fn a_title_at_the_limit_is_kept_whole() {
    let r = Repo::new("fits");
    let title = &LONG[..120];
    let o = r.run(
        &["record", "intent", "--title", title, "--json"],
        "Problem: body text.\n",
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v.get("moved").is_none(), "{v}");
    let text = std::fs::read_to_string(r.root().join(v["path"].as_str().unwrap())).unwrap();
    assert!(text.contains(&format!("title = \"{title}\"")), "{text}");
    let body = text.split_once("+++\n\n").unwrap().1;
    assert_eq!(body, "Problem: body text.\n", "{text}");
}

/// int-d188gs#ac5: plan's refusal of a goal over 120 bytes where the
/// intent id goes names a command `record` takes: the goal in the body,
/// under a title cut from it.
#[test]
fn a_long_goal_gets_a_command_that_fits() {
    let r = Repo::new("goal");
    let plan = json!({"intent": LONG, "tasks": [{"goal": "t", "files": ["README.md"]}]});
    let o = r.run(&["plan", "--json"], &plan.to_string());
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(o.status.code(), Some(2), "{err}");
    let line = err
        .lines()
        .map(str::trim)
        .find(|l| l.contains("ktb record intent --title "))
        .unwrap_or_else(|| panic!("no record command in: {err}"));
    let bin = env!("CARGO_BIN_EXE_ktb");
    let path = format!(
        "{}:{}",
        Path::new(bin).parent().unwrap().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = Command::new("sh")
        .args(["-c", line])
        .current_dir(r.root())
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", r.dir.join("home"))
        .env("KTESIO_APPS_DIR", &r.dir)
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{line}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let text = std::fs::read_to_string(r.root().join(v["path"].as_str().unwrap())).unwrap();
    let title = text
        .lines()
        .find_map(|l| l.strip_prefix("title = \""))
        .unwrap()
        .trim_end_matches('"');
    assert!(
        title.len() <= 120 && LONG.starts_with(title.trim_end_matches("...")),
        "{text}"
    );
    assert_eq!(
        text.split_once("+++\n\n").unwrap().1,
        format!("{LONG}\n"),
        "{text}"
    );
}
