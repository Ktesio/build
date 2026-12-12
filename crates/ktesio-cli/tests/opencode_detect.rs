//! `ktb init` detects OpenCode from PATH, its config folder or its own repo
//! config files, never from a bare `.opencode` (int-qgbqyf#ac6).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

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

fn dir(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("ktesio-ocdetect-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for s in ["repo/.git", "home", "apps", "bin", "xdg"] {
        std::fs::create_dir_all(d.join(s)).unwrap();
    }
    std::fs::write(d.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    Tmp(d)
}

/// Whether `ktb init --dry-run` lists opencode, with `$HOME`, a PATH of the
/// ktb folder plus `bin`, and the given `XDG_CONFIG_HOME`.
fn detected(d: &Path, xdg: Option<&Path>) -> bool {
    let ktb = env!("CARGO_BIN_EXE_ktb");
    let path = std::env::join_paths([Path::new(ktb).parent().unwrap(), &d.join("bin")]).unwrap();
    let mut c = Command::new(ktb);
    c.args(["init", "--dry-run", "--json"])
        .current_dir(d.join("repo"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", d.join("home"))
        .env("PATH", path)
        .env("KTESIO_APPS_DIR", d.join("apps"));
    if let Some(x) = xdg {
        c.env("XDG_CONFIG_HOME", x);
    }
    let o = c.output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    // With no host found at all, init refuses.
    if err.contains("no supported host found") {
        return false;
    }
    assert!(o.status.success(), "{err}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["host"] == "opencode")
}

fn repo_file(name: &str, file: &str) -> bool {
    let d = dir(name);
    let p = d.join("repo").join(file);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    if file.ends_with("agents") {
        std::fs::create_dir(&p).unwrap();
    } else {
        std::fs::write(&p, "{}").unwrap();
    }
    detected(&d, None)
}

#[test]
fn nothing_is_not_detected() {
    let d = dir("none");
    assert!(!detected(&d, None));
}

#[test]
fn opencode_on_path() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("path");
    let bin = d.join("bin/opencode");
    std::fs::write(&bin, "#!/bin/sh\necho 2.0.0\n").unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(detected(&d, None));
}

#[test]
fn home_config_folder() {
    let d = dir("home");
    std::fs::create_dir_all(d.join("home/.config/opencode")).unwrap();
    assert!(detected(&d, None));
}

#[test]
fn absolute_xdg_config_home() {
    let d = dir("xdg");
    std::fs::create_dir_all(d.join("xdg/opencode")).unwrap();
    assert!(detected(&d, Some(&d.join("xdg"))));
}

#[test]
fn relative_xdg_config_home_is_ignored() {
    let d = dir("relxdg");
    // The folder exists under the relative path, not under `$HOME`.
    std::fs::create_dir_all(d.join("repo/rel/opencode")).unwrap();
    assert!(!detected(&d, Some(Path::new("rel"))));
    // Ignored, so `$HOME/.config/opencode` still counts.
    std::fs::create_dir_all(d.join("home/.config/opencode")).unwrap();
    assert!(detected(&d, Some(Path::new("rel"))));
}

#[test]
fn repo_config_files() {
    for (i, f) in [
        "opencode.json",
        "opencode.jsonc",
        ".opencode/opencode.json",
        ".opencode/opencode.jsonc",
        ".opencode/agents",
    ]
    .iter()
    .enumerate()
    {
        assert!(repo_file(&format!("file{i}"), f), "{f}");
    }
}

#[test]
fn bare_opencode_folder_is_not_enough() {
    let d = dir("commands");
    std::fs::create_dir_all(d.join("repo/.opencode/commands")).unwrap();
    assert!(!detected(&d, None));
}
