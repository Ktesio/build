//! OpenCode is a fifth host: `ktb init` writes its default tiers and keeps
//! an existing `[tiers.opencode]` (int-qgbqyf#ac3). `ktb run` starts it
//! when named, and a repo whose only host is OpenCode runs on it
//! (int-rxnxk1#ac4).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A temp folder that is removed when dropped, also when a test fails.
struct Tmp(PathBuf);

impl std::ops::Deref for Tmp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo(name: &str, toml: &str) -> Tmp {
    let dir = std::env::temp_dir().join(format!("ktesio-opencode-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::write(dir.join("repo/ktesio.toml"), toml).unwrap();
    Tmp(dir)
}

fn init(dir: &Path, host: &str) {
    let bin = env!("CARGO_BIN_EXE_ktb");
    let o = Command::new(bin)
        .args(["init", "--host", host])
        .current_dir(dir.join("repo"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", dir.join("home"))
        .env("PATH", Path::new(bin).parent().unwrap())
        .env("KTESIO_APPS_DIR", dir.join("apps"))
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

fn toml(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("repo/ktesio.toml")).unwrap()
}

fn section<'a>(t: &'a str, name: &str) -> &'a str {
    let at = t.find(&format!("[tiers.{name}]")).expect(name);
    let rest = &t[at + 1..];
    &t[at..at + 1 + rest.find("\n[").unwrap_or(rest.len())]
}

#[test]
fn init_writes_default_opencode_tiers() {
    let d = repo("default", "[index]\nmodel = \"off\"\n");
    init(&d, "opencode");
    let t = toml(&d);
    let s = section(&t, "opencode");
    for (tier, effort) in [("fast", "low"), ("balanced", "medium"), ("deep", "high")] {
        let line = s
            .lines()
            .find(|l| l.starts_with(tier))
            .unwrap_or_else(|| panic!("{tier} in {s}"));
        assert!(
            line.contains("\"default\"") && line.contains(effort),
            "{line}"
        );
    }
}

#[test]
fn init_keeps_an_existing_opencode_tiers_section() {
    let own = "[index]\nmodel = \"off\"\n\n[tiers.opencode]\nfast = { model = \"acme/small\", effort = \"low\" }\nbalanced = { model = \"acme/mid\", effort = \"medium\" }\ndeep = { model = \"acme/big\", effort = \"high\" }\n";
    let d = repo("own", own);
    init(&d, "opencode");
    let t = toml(&d);
    assert!(t.contains("acme/small") && t.contains("acme/big"), "{t}");
    assert!(!section(&t, "opencode").contains("\"default\""), "{t}");
}

#[test]
fn other_hosts_tiers_are_unchanged() {
    let d = repo("others", "[index]\nmodel = \"off\"\n");
    init(&d, "claude,codex");
    let t = toml(&d);
    assert!(section(&t, "claude").contains("haiku"), "{t}");
    assert!(section(&t, "codex").contains("\"default\""), "{t}");
    assert!(!t.contains("[tiers.opencode]"), "{t}");
}

const TIERS: &str = "fast = { model = \"default\", effort = \"low\" }\nbalanced = { model = \"default\", effort = \"medium\" }\ndeep = { model = \"default\", effort = \"high\" }\n";

/// A git repo with the given tier tables and a fake `zcode` on PATH. Nothing
/// starts a real host: runs are dry (opencode_run.rs runs a fake one).
fn run_repo(name: &str, hosts: &[&str]) -> Tmp {
    let mut t = String::from("[index]\nmodel = \"off\"\n");
    for h in hosts {
        t.push_str(&format!("\n[tiers.{h}]\n{TIERS}"));
    }
    let d = repo(name, &t);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    let z = d.join("bin/zcode");
    std::fs::write(&z, "#!/bin/sh\nexit 0\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&z, std::fs::Permissions::from_mode(0o755)).unwrap();
    let g = Command::new("git")
        .args(["init", "-q"])
        .current_dir(d.join("repo"))
        .status()
        .unwrap();
    assert!(g.success());
    d
}

fn ktb(dir: &Path, args: &[&str], stdin: &str) -> Output {
    let bin = env!("CARGO_BIN_EXE_ktb");
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        dir.join("bin").display(),
        Path::new(bin).parent().unwrap().display()
    );
    let mut c = Command::new(bin);
    c.args(args)
        .arg("--json")
        .current_dir(dir.join("repo"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", dir.join("home"))
        .env("PATH", path)
        .env("KTESIO_APPS_DIR", dir.join("apps"))
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut ch = c.spawn().unwrap();
    ch.stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    ch.wait_with_output().unwrap()
}

fn plan(dir: &Path) -> String {
    let p = r#"{"tasks":[{"goal":"write the work file","files":["work.txt"],"check":"test -f work.txt"}]}"#;
    let o = ktb(dir, &["plan"], p);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    v["slice"].as_str().expect("slice").to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// int-rxnxk1#ac4: `ktb run --host opencode` starts `opencode run`.
#[test]
fn run_named_opencode_starts_opencode_run() {
    let d = run_repo("run-named", &["opencode", "zcode"]);
    let slice = plan(&d);
    let o = ktb(&d, &["run", &slice, "--dry-run", "--host", "opencode"], "");
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["runner"], "opencode", "{v}");
    let argv = v["tasks"][0]["attempts"][0]["failure"].as_str().unwrap();
    assert!(argv.starts_with("opencode run --standalone "), "{v}");
}

/// int-rxnxk1#ac4: a repo whose only host is OpenCode runs on it.
#[test]
fn run_without_a_host_runs_an_opencode_only_repo_on_opencode() {
    let d = run_repo("run-default", &["opencode"]);
    let slice = plan(&d);
    let o = ktb(&d, &["run", &slice, "--dry-run"], "");
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["runner"], "opencode", "{v}");
}

#[test]
fn init_takes_claude_and_opencode_together() {
    let d = repo("pair", "[index]\nmodel = \"off\"\n");
    init(&d, "claude,opencode");
    let t = toml(&d);
    assert!(
        t.contains("[tiers.claude]") && t.contains("[tiers.opencode]"),
        "{t}"
    );
}

#[test]
fn unknown_host_error_lists_opencode() {
    let d = repo("unknown", "[index]\nmodel = \"off\"\n");
    let o = ktb(&d, &["init", "--host", "bogus"], "");
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("copilot, zcode or opencode"),
        "{}",
        stderr(&o)
    );
}
