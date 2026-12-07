//! OpenCode is a fifth host: `ktb init` writes its default tiers and keeps
//! an existing `[tiers.opencode]` (int-qgbqyf#ac3).

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(name: &str, toml: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ktesio-opencode-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::write(dir.join("repo/ktesio.toml"), toml).unwrap();
    dir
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
