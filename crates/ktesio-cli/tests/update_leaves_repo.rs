//! `ktb update` replaces the binary and leaves the repo's tracked files to
//! `ktb init` (issue #159), against a file:// index and release folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let d = std::env::temp_dir().join(format!("ktesio-upleave-{name}-{}", std::process::id()));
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
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_HOME", self.0.join("kh"))
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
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
    fn json_in(&self, dir: &Path, exe: &Path, args: &[&str]) -> Value {
        let o = self.run_in(dir, exe, args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// A repo set up for claude by this build.
    fn repo(&self) -> PathBuf {
        let repo = self.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        self.json_in(&repo, &ktb(), &["init", "--host", "claude", "--json"]);
        repo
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

/// Every file under `dir` with its bytes, the cache aside.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.ends_with(".ktesio/cache") {
                continue;
            }
            let t = e.file_type().unwrap();
            if t.is_dir() {
                todo.push(p);
            } else if t.is_file() {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// int-vg9cj4#ac1, int-vg9cj4#ac2, int-vg9cj4#ac3: with ktb already the
/// latest and the repo's files behind it, `ktb update` writes nothing there
/// and names the files and `ktb init`; `ktb update --init` writes them.
#[test]
fn update_reports_a_stale_repo_and_writes_nothing() {
    let s = Sandbox::new("latest");
    s.index(&[env!("CARGO_PKG_VERSION")]);
    let repo = s.repo();
    let skill = repo.join(".agents/skills/ktb-help/SKILL.md");
    let stamp = repo.join(".ktesio/installed");
    std::fs::write(&skill, "old\n").unwrap();
    std::fs::write(&stamp, "0.0.1 00000000\n").unwrap();
    let before = snapshot(&repo);

    let v = s.json_in(&repo, &ktb(), &["update", "--json"]);
    assert_eq!(v["updated"], false, "{v}");
    assert_eq!(
        snapshot(&repo),
        before,
        "`ktb update` wrote in the repo: {v}"
    );
    let r = &v["repo"];
    assert_eq!(r["stale"], true, "{v}");
    assert_eq!(
        r["files"],
        serde_json::json!([".agents/skills/ktb-help/SKILL.md", ".ktesio/installed"]),
        "{v}"
    );
    assert_eq!(r["changed"], 2, "{v}");
    assert_eq!(r["next"], "ktb init", "{v}");
    assert!(r.get("error").is_none(), "{v}");

    // Under sudo the listing still works, since it writes nothing; the
    // dry run with `--init` names no `next`: the person already asked.
    let o = s
        .cmd(&repo, &ktb(), &["update", "--json"])
        .env("SUDO_UID", "501")
        .output()
        .unwrap();
    let sudo: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(sudo["repo"]["files"], r["files"], "{sudo}");
    let dry = s.json_in(&repo, &ktb(), &["update", "--dry-run", "--init", "--json"]);
    assert_eq!(dry["repo"]["files"], r["files"], "{dry}");
    assert!(dry["repo"].get("next").is_none(), "{dry}");
    assert_eq!(snapshot(&repo), before);

    // The opt-in writes them, as `ktb update` did before.
    let v = s.json_in(&repo, &ktb(), &["update", "--init", "--json"]);
    assert_eq!(v["repo"]["files"], r["files"], "{v}");
    assert!(v["repo"].get("next").is_none(), "{v}");
    assert_ne!(std::fs::read_to_string(&skill).unwrap(), "old\n");
    assert!(
        std::fs::read_to_string(&stamp)
            .unwrap()
            .starts_with(env!("CARGO_PKG_VERSION"))
    );

    // A current repo: nothing to name.
    let v = s.json_in(&repo, &ktb(), &["update", "--json"]);
    assert_eq!(v["repo"]["stale"], false, "{v}");
    assert!(v["repo"].get("next").is_none(), "{v}");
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

    /// A v9.9.9 release whose `ktb` is a script. Its `init` records its
    /// arguments, writes `written` in the repo unless it is a dry run, and
    /// prints one changed file.
    fn release(s: &Sandbox) {
        let name = format!("ktb-v9.9.9-{}", target());
        let rel = s.0.join("rel/v9.9.9");
        std::fs::create_dir_all(rel.join(&name)).unwrap();
        let bin = rel.join(&name).join("ktb");
        let script = "#!/bin/sh\nif [ \"$1\" = init ]; then\n  echo \"$*\" > \"$HOME/init-args\"\n  case \"$*\" in *--dry-run*) ;; *) echo x > written ;; esac\n  echo '{\"steps\":[{\"path\":\".ktesio/installed\",\"state\":\"updated\"}]}'\n  exit 0\nfi\necho 'ktb 9.9.9'\n";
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
        std::fs::write(rel.join("SHA256SUMS"), sum.stdout).unwrap();
    }

    fn install_copy(dir: &Path) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let to = dir.join("ktb");
        std::fs::copy(ktb(), &to).unwrap();
        to
    }

    /// Update to the fake 9.9.9 from inside a repo, with `extra` flags.
    fn update(name: &str, extra: &[&str]) -> (Sandbox, PathBuf, Value, String) {
        let s = Sandbox::new(name);
        s.index(&["9.9.9"]);
        release(&s);
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo();
        let mut args = vec!["update"];
        args.extend(extra);
        args.push("--json");
        let v = s.json_in(&repo, &exe, &args);
        assert_eq!(v["updated"], true, "{v}");
        let init = std::fs::read_to_string(s.0.join("home/init-args")).unwrap();
        (s, repo, v, init.trim().to_string())
    }

    /// int-vg9cj4#ac1, int-vg9cj4#ac2: after installing a newer ktb, that
    /// ktb's `init` is only asked what it would change.
    #[test]
    fn the_new_binary_is_asked_not_run() {
        let (_s, repo, v, init) = update("newlook", &[]);
        assert_eq!(init, "init --host claude --json --dry-run");
        assert!(!repo.join("written").exists(), "init wrote in the repo");
        let r = &v["repo"];
        assert_eq!(r["stale"], true, "{v}");
        assert_eq!(r["files"], serde_json::json!([".ktesio/installed"]), "{v}");
        assert_eq!(r["next"], "ktb init", "{v}");
    }

    /// int-vg9cj4#ac3: `--init` runs the new ktb's `init` for real.
    #[test]
    fn init_flag_refreshes_with_the_new_binary() {
        let (_s, repo, v, init) = update("newinit", &["--init"]);
        assert_eq!(init, "init --host claude --json");
        assert!(repo.join("written").exists());
        assert_eq!(v["repo"]["changed"], 1, "{v}");
        assert!(v["repo"].get("next").is_none(), "{v}");
    }
}
