//! Self-update end to end, against a file:// index and release folder.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let d = std::env::temp_dir().join(format!("ktesio-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::fs::create_dir_all(d.join("index/kt/es")).unwrap();
        Sandbox(d)
    }
    fn index(&self, versions: &[&str]) {
        let body: String = versions
            .iter()
            .map(|v| format!("{{\"name\":\"ktesio-build\",\"vers\":\"{v}\",\"yanked\":false}}\n"))
            .collect();
        std::fs::write(self.0.join("index/kt/es/ktesio-build"), body).unwrap();
    }
    fn run(&self, exe: &Path, args: &[&str]) -> Output {
        self.run_in(&self.0, exe, args)
    }
    fn run_in(&self, dir: &Path, exe: &Path, args: &[&str]) -> Output {
        // A freshly copied binary can fail to exec with ETXTBSY while another
        // test thread forks; retry briefly.
        for _ in 0..50 {
            match self.cmd(dir, exe, args).output() {
                Err(e) if e.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
                r => return r.unwrap(),
            }
        }
        self.cmd(dir, exe, args).output().unwrap()
    }
    fn cmd(&self, dir: &Path, exe: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(exe);
        c.args(args)
            .current_dir(dir)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_HOME", self.0.join("kh"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.0.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.0.join("rel").display()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn json(&self, exe: &Path, args: &[&str]) -> Value {
        self.json_in(&self.0, exe, args)
    }
    fn json_in(&self, dir: &Path, exe: &Path, args: &[&str]) -> Value {
        let o = self.run_in(dir, exe, args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ktb() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ktb"))
}

/// Agents run ktb piped: they must not touch the cache or the network.
#[test]
fn piped_runs_never_check() {
    let s = Sandbox::new("piped");
    s.index(&["9.9.9"]);
    let o = s.run(&ktb(), &["--version"]);
    assert!(o.status.success());
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!s.0.join("kh/update").exists());
}

#[test]
fn dry_run_reports_latest_and_caches_it() {
    let s = Sandbox::new("dry");
    s.index(&["0.0.1", "9.9.9", "10.0.0-rc.1"]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["latest"], "9.9.9", "{v}");
    assert_eq!(v["update"], true, "{v}");
    let cache = std::fs::read_to_string(s.0.join("kh/update")).unwrap();
    assert!(cache.contains("latest 9.9.9"), "{cache}");

    s.index(&[env!("CARGO_PKG_VERSION")]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["update"], false, "{v}");
}

#[test]
fn unreachable_index_is_an_environment_error() {
    let s = Sandbox::new("down");
    let o = s.run(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(o.status.code(), Some(3), "{o:?}");
}

#[test]
fn a_source_build_is_told_how_to_update() {
    let s = Sandbox::new("source");
    s.index(&["9.9.9"]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["method"], "source", "{v}");
    let o = s.run(&ktb(), &["update", "--json"]);
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    assert!(String::from_utf8_lossy(&o.stderr).contains("cargo install --path"));
}

/// int-q33ghc#ac2: when the repo can't be refreshed, the reply says why and
/// nothing is written.
#[test]
fn update_says_why_a_repo_was_left_alone() {
    let s = Sandbox::new("left");
    s.index(&[env!("CARGO_PKG_VERSION")]);
    let repo = s.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    s.json_in(&repo, &ktb(), &["init", "--host", "claude", "--json"]);
    let stamp = repo.join(".ktesio/installed");
    let why = |stamp_text: &str, sudo: bool| {
        std::fs::write(&stamp, stamp_text).unwrap();
        let mut c = s.cmd(&repo, &ktb(), &["update", "--init", "--json"]);
        if sudo {
            c.env("SUDO_UID", "501");
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["repo"]["changed"], 0, "{v}");
        assert_eq!(std::fs::read_to_string(&stamp).unwrap(), stamp_text);
        v["repo"]["error"].as_str().unwrap_or_default().to_string()
    };
    // Written by a ktb no release matches: init would only refuse.
    assert!(why("99.0.0 00000000\n", false).contains("newer than the latest release"));
    assert!(why("0.0.1 00000000\n", true).contains("sudo"));
    // No host to refresh for.
    std::fs::write(repo.join("ktesio.toml"), "").unwrap();
    assert!(why("0.0.1 00000000\n", false).contains("names no host"));
}

/// Copy the built ktb to `dir` and return its path.
/// int-e7wcqn#ac3: a repo whose files a newer ktb wrote, with that ktb (or
/// a later one) out: the real run installs it and refreshes, so the dry run
/// reports no error and plans nothing with this ktb.
#[test]
fn dry_run_leaves_a_newer_stamp_to_the_newer_ktb() {
    let s = Sandbox::new("drynewer");
    s.index(&["9.9.9"]);
    let repo = s.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    s.json_in(&repo, &ktb(), &["init", "--host", "claude", "--json"]);
    std::fs::write(repo.join(".ktesio/installed"), "9.9.0 00000000\n").unwrap();
    let v = s.json_in(&repo, &ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["update"], true, "{v}");
    assert_eq!(v["repo"]["stale"], true, "{v}");
    assert!(v["repo"].get("error").is_none(), "{v}");
    assert_eq!(v["repo"]["changed"], 0, "{v}");
}

fn install_copy(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let to = dir.join(ktb().file_name().unwrap());
    std::fs::copy(ktb(), &to).unwrap();
    to
}

/// int-4ekwpx#ac1, int-4ekwpx#ac2: a ktb that mise installed is pinned by a
/// config file. `update` names the way to move the pin and leaves the binary
/// alone, where it used to replace the file inside mise's version folder.
#[test]
fn a_mise_install_is_left_to_mise() {
    let s = Sandbox::new("mise");
    s.index(&["9.9.9"]);
    let exe = install_copy(&s.0.join("home/.local/share/mise/installs/github-ktesio-build/0.0.5"));
    let before = std::fs::read(&exe).unwrap();
    let v = s.json(&exe, &["update", "--dry-run", "--json"]);
    assert_eq!(v["method"], "mise", "{v}");
    let how = "set its version to 9.9.9 in the mise config that pins it (in mise.toml: \"github:Ktesio/build\" = \"9.9.9\"), then run `mise install`";
    assert_eq!(v["command"], how, "{v}");
    let o = s.run(&exe, &["update", "--json"]);
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains(&format!(
            "is installed by mise, which pins its version. If the pin has moved, run `mise install`. To move it to 9.9.9: {how}"
        )),
        "{err}"
    );
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        before,
        "the binary is untouched"
    );
    let left: Vec<_> = std::fs::read_dir(exe.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, [exe.file_name().unwrap()], "nothing was downloaded");

    // At the pinned version nothing is said about the pin, and a stale repo
    // is refreshed with `--init` as with any other install (int-vg9cj4#ac3).
    s.index(&[env!("CARGO_PKG_VERSION")]);
    let repo = s.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    s.json_in(&repo, &exe, &["init", "--host", "claude", "--json"]);
    std::fs::write(repo.join(".ktesio/installed"), "0.0.1 00000000\n").unwrap();
    let v = s.json_in(&repo, &exe, &["update", "--init", "--json"]);
    assert_eq!(v["update"], false, "{v}");
    assert_eq!(v["method"], "mise", "{v}");
    assert_eq!(v["repo"]["changed"], 1, "{v}");

    // A mise data folder that was moved is named by MISE_DATA_DIR.
    let data = s.0.join("tools");
    let exe = install_copy(&data.join("installs/github-ktesio-build/0.0.5"));
    let o = s
        .cmd(&s.0, &exe, &["update", "--dry-run", "--json"])
        .env("MISE_DATA_DIR", &data)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["method"], "mise", "{v}");
    let v = s.json(&exe, &["update", "--dry-run", "--json"]);
    assert_eq!(
        v["method"], "binary",
        "without it the path says nothing: {v}"
    );
}

/// int-4ekwpx#ac3: the Updating page names the mise method, shows the pin
/// and says where the version that wrote the skills is recorded.
#[test]
fn the_docs_show_the_mise_pin() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/content/docs/getting-started.md"
    );
    let page = std::fs::read_to_string(path).expect("docs/content/docs/getting-started.md");
    for want in [
        "| a mise `installs` folder | mise |",
        "### Pinning a version for a repo",
        "\"github:Ktesio/build\" = \"",
        "`.ktesio/installed`, which names the `ktb` that wrote them",
    ] {
        assert!(page.contains(want), "getting-started.md lost {want:?}");
    }
}

#[test]
fn cargo_installs_update_with_cargo() {
    let s = Sandbox::new("cargo");
    s.index(&["9.9.9"]);
    let exe = install_copy(&s.0.join("home/.cargo/bin"));
    let v = s.json(&exe, &["update", "--dry-run", "--json"]);
    assert_eq!(v["method"], "cargo", "{v}");
    assert_eq!(
        v["command"], "cargo install --locked ktesio-build@9.9.9",
        "{v}"
    );
}

/// A repo set up for claude, with its skills and stamp made out of date.
/// `update --init` reports and refreshes it (int-q33ghc#ac2, int-vg9cj4#ac3),
/// and the dry run names the files the real run then changes
/// (int-e7wcqn#ac1, int-e7wcqn#ac2).
#[test]
fn update_refreshes_the_repo_it_runs_in() {
    let s = Sandbox::new("repo");
    s.index(&[env!("CARGO_PKG_VERSION")]);
    let repo = s.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    s.json_in(&repo, &ktb(), &["init", "--host", "claude", "--json"]);
    let skill = repo.join(".agents/skills/ktb-help/SKILL.md");
    let stamp = repo.join(".ktesio/installed");
    std::fs::write(&skill, "old\n").unwrap();
    std::fs::write(&stamp, "0.0.1 00000000\n").unwrap();

    let dry = s.json_in(&repo, &ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(dry["repo"]["stale"], true, "{dry}");
    assert_eq!(
        dry["repo"]["files"],
        serde_json::json!([".agents/skills/ktb-help/SKILL.md", ".ktesio/installed"]),
        "{dry}"
    );
    assert_eq!(dry["repo"]["changed"], 2, "{dry}");
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), "old\n");
    assert_eq!(std::fs::read_to_string(&stamp).unwrap(), "0.0.1 00000000\n");

    let v = s.json_in(&repo, &ktb(), &["update", "--init", "--json"]);
    assert_eq!(v["repo"]["stale"], true, "{v}");
    assert_eq!(v["repo"]["changed"], dry["repo"]["changed"], "{v}");
    assert_eq!(v["repo"]["files"], dry["repo"]["files"], "{v}");
    assert!(v["repo"].get("error").is_none(), "{v}");
    assert!(!std::fs::read_to_string(&skill).unwrap().contains("old"));
    assert!(
        std::fs::read_to_string(&stamp)
            .unwrap()
            .starts_with(env!("CARGO_PKG_VERSION"))
    );

    let v = s.json_in(&repo, &ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["repo"]["stale"], false, "{v}");
    assert_eq!(v["repo"]["changed"], 0, "{v}");
    assert!(v["repo"].get("files").is_none(), "{v}");
    let v = s.json_in(&repo, &ktb(), &["update", "--init", "--json"]);
    assert_eq!(v["repo"]["stale"], false, "{v}");
    assert_eq!(v["repo"]["changed"], 0, "{v}");

    let v = s.json(&ktb(), &["update", "--json"]);
    assert!(v.get("repo").is_none(), "{v}");
}

#[cfg(unix)]
mod binary {
    use super::*;

    fn target() -> &'static str {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
            ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
            ("macos", "aarch64") => "aarch64-apple-darwin",
            _ => "x86_64-apple-darwin",
        }
    }

    /// A v9.9.9 release whose `ktb` is a script that prints its version.
    fn release(s: &Sandbox, good_sum: bool) {
        release_with(s, good_sum, INIT_OK)
    }

    /// The fake binary's `init` branch: record the call, print three steps.
    const INIT_OK: &str = "echo \"$PWD $*\" > \"$HOME/init-args\"\n  echo '{\"steps\":[{\"path\":\"a\",\"state\":\"updated\"},{\"path\":\"b\",\"state\":\"unchanged\"},{\"path\":\"c\",\"state\":\"skipped\"}]}'";
    const INIT_FAIL: &str = "echo 'warming up' >&2\n  echo 'init broke' >&2\n  exit 1";

    fn release_with(s: &Sandbox, good_sum: bool, init: &str) {
        let name = format!("ktb-v9.9.9-{}", target());
        let rel = s.0.join("rel/v9.9.9");
        std::fs::create_dir_all(rel.join(&name)).unwrap();
        let bin = rel.join(&name).join("ktb");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = init ]; then\n  {init}\n  exit 0\nfi\necho 'ktb 9.9.9'\n"
        );
        std::fs::write(&bin, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let archive = format!("{name}.tar.gz");
        let st = Command::new("tar")
            .args(["-czf", &archive, &name])
            .current_dir(&rel)
            .status()
            .unwrap();
        assert!(st.success());
        std::fs::remove_dir_all(rel.join(&name)).unwrap();
        let sum = Command::new("sh")
            .arg("-c")
            .arg(format!(
                "sha256sum {archive} 2>/dev/null || shasum -a 256 {archive}"
            ))
            .current_dir(&rel)
            .output()
            .unwrap();
        let mut sums = String::from_utf8(sum.stdout).unwrap();
        if !good_sum {
            sums = format!("{}{}", "0".repeat(64), &sums[64..]);
        }
        std::fs::write(
            rel.join("SHA256SUMS"),
            format!("{}  other.zip\n{sums}", "1".repeat(64)),
        )
        .unwrap();
    }

    #[test]
    fn replaces_itself_with_the_release_binary() {
        let s = Sandbox::new("binary");
        s.index(&["9.9.9"]);
        release(&s, true);
        let exe = install_copy(&s.0.join("bin"));
        let v = s.json(&exe, &["update", "--json"]);
        assert_eq!(
            (&v["method"], &v["updated"]),
            (&"binary".into(), &true.into()),
            "{v}"
        );
        let o = s.run(&exe, &["--version"]);
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "ktb 9.9.9");
        let left: Vec<_> = std::fs::read_dir(s.0.join("bin")).unwrap().collect();
        assert_eq!(left.len(), 1, "temp files left: {left:?}");
    }

    #[test]
    fn a_bad_checksum_leaves_ktb_alone() {
        let s = Sandbox::new("badsum");
        s.index(&["9.9.9"]);
        release(&s, false);
        let exe = install_copy(&s.0.join("bin"));
        let o = s.run(&exe, &["update", "--json"]);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("checksum mismatch"));
        let o = s.run(&exe, &["--version"]);
        let want = format!("ktb {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), want);
        assert_eq!(std::fs::read_dir(s.0.join("bin")).unwrap().count(), 1);
    }

    /// With `--init`, the new binary's `init` refreshes the repo; its steps
    /// are counted. int-q33ghc#ac2, int-vg9cj4#ac3
    #[test]
    fn the_new_binary_refreshes_the_repo() {
        let s = Sandbox::new("newrepo");
        s.index(&["9.9.9"]);
        release(&s, true);
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        s.json_in(&repo, &exe, &["init", "--host", "claude", "--json"]);
        let v = s.json_in(&repo, &exe, &["update", "--init", "--json"]);
        assert_eq!(v["updated"], true, "{v}");
        assert_eq!(v["repo"]["changed"], 1, "{v}");
        assert_eq!(v["repo"]["skipped"], 1, "{v}");
        assert!(v["repo"].get("error").is_none(), "{v}");
        let args = std::fs::read_to_string(s.0.join("home/init-args")).unwrap();
        let args = args.trim();
        assert!(args.ends_with("init --host claude --json"), "{args}");
        let want = repo.canonicalize().unwrap();
        let got = args.split(' ').next().unwrap();
        assert_eq!(Path::new(got).canonicalize().unwrap(), want, "{args}");
    }

    /// A failing refresh is reported, not fatal. int-q33ghc#ac2
    #[test]
    fn a_failed_refresh_does_not_fail_the_update() {
        let s = Sandbox::new("initfail");
        s.index(&["9.9.9"]);
        release_with(&s, true, INIT_FAIL);
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        s.json_in(&repo, &exe, &["init", "--host", "claude", "--json"]);
        let o = s.run_in(&repo, &exe, &["update", "--json"]);
        assert_eq!(o.status.code(), Some(0), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["updated"], true, "{v}");
        assert_eq!(v["repo"]["error"], "init broke", "{v}");
        assert_eq!(v["repo"]["changed"], 0, "{v}");
    }
}
