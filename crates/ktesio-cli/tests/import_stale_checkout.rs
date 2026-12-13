//! End-to-end: `init` and `import` say when HEAD is behind its upstream,
//! and a writing import waits for a pull or `--force`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A clone one commit behind its origin, as after a fetch.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("origin")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&r.dir.join("origin"), &["init", "-q", "-b", "main"]);
        for m in ["one", "two"] {
            r.git(
                &r.dir.join("origin"),
                &["commit", "-q", "--allow-empty", "-m", m],
            );
        }
        r.git(&r.dir, &["clone", "-q", "origin", "repo"]);
        r.git(&r.root(), &["reset", "-q", "--hard", "HEAD~1"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".ktesio/.keep", "");
        r.put(
            "_bmad-output/planning-artifacts/prd.md",
            "# PRD: Shop\n\n## Functional Requirements\n\n- A cart holds items.\n",
        );
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, at: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(at)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap()
    }
    /// `ktb` at a terminal, through `script`: what the person sees.
    #[cfg(unix)]
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{a}'"))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = c
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // `script` ends when its input does: keep it open until ktb exits.
        let stdin = child.stdin.take();
        let o = child.wait_with_output().unwrap();
        drop(stdin);
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-n3ezwr: a checkout behind its upstream is named by `init` and a
/// dry-run import, and a writing import refuses it without `--force`.
#[test]
fn a_checkout_behind_its_upstream_is_named_and_import_waits() {
    let r = Repo::new("import-stale-checkout");
    let behind = serde_json::json!({"commits": 1, "upstream": "origin/main"});

    // int-n3ezwr#ac1: init and a dry run say how far behind, and go on.
    let init = r.json(&["init", "--host", "claude", "--dry-run", "--json"]);
    assert_eq!(init["behind"], behind, "{init}");
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(dry["behind"], behind, "{dry}");
    #[cfg(unix)]
    for args in [
        &["init", "--host", "claude", "--dry-run"][..],
        &["import", "--from", "bmad", "--dry-run"],
    ] {
        let text = r.tty(args);
        assert!(
            text.contains("warning: HEAD is 1 commit behind origin/main (as of the last fetch)"),
            "{args:?}: {text}"
        );
    }

    // int-n3ezwr#ac2: a writing import stops, writes nothing, says what to do.
    let o = r.run(&["import", "--from", "bmad", "--json"]);
    assert_eq!(o.status.code(), Some(3));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("1 commit behind origin/main") && err.contains("--force"),
        "{err}"
    );
    assert!(!r.root().join(".ktesio/intents").exists());
    let o = r.run(&["import", "--from", "bmad", "--cleanup", "--json"]);
    assert_eq!(o.status.code(), Some(3));

    // int-n3ezwr#ac3: --force imports this checkout as it is.
    let out = r.json(&["import", "--from", "bmad", "--force", "--json"]);
    assert_eq!(out["behind"], behind, "{out}");
    assert_eq!(out["counts"]["intent:new"], 1, "{out}");

    // int-n3ezwr#ac4: up to date, there is nothing to say.
    r.git(&r.root(), &["merge", "-q", "--ff-only", "origin/main"]);
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(dry.get("behind").is_none(), "{dry}");

    // int-n3ezwr#ac2: a branch with commits of its own on top is warned,
    // not stopped.
    let origin = r.dir.join("origin");
    r.git(&origin, &["commit", "-q", "--allow-empty", "-m", "three"]);
    r.git(&r.root(), &["fetch", "-q"]);
    r.git(&r.root(), &["commit", "-q", "--allow-empty", "-m", "local"]);
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(
        out["behind"],
        serde_json::json!({"commits": 1, "ahead": 1, "upstream": "origin/main"}),
        "{out}"
    );
    // int-n3ezwr#ac4: with no upstream there is nothing to compare.
    r.git(&r.root(), &["branch", "--unset-upstream"]);
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(dry.get("behind").is_none(), "{dry}");
}
