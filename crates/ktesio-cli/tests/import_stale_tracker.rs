//! End-to-end: import names tracker stories not marked done that a merge
//! commit already names.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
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
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap();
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

const IA: &str = "_bmad-output/implementation-artifacts";

/// int-4k7gwd: a story the tracker has not marked done, named by a
/// squash merge `(1-1) (#12)` or a merged branch, is listed in
/// `tracker.merged`; a plain commit naming a story is not a merge.
#[test]
fn merged_stories_the_tracker_left_open_are_named() {
    let r = Repo::new("import-stale-tracker");
    // Before the tracker: an older plan that used the same numbers.
    r.git(&[
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "feat: search (3-1) (#2)",
    ]);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: review\n  1-2-logout: in-progress\n  1-3-reset: in-progress\n  1-4-cart: review\n  2-1-export: done\n  2-2-import: backlog\n  3-1-search: in-progress\n",
    );
    for k in [
        "1-1-login",
        "1-2-logout",
        "1-3-reset",
        "1-4-cart",
        "2-1-export",
        "2-2-import",
        "3-1-search",
    ] {
        r.put(
            &format!("{IA}/{k}.md"),
            &format!("# Story {k}\n\n## Acceptance Criteria\n\n- it works\n"),
        );
    }
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "chore: plan the sprint"]);
    for m in [
        "feat: login (1-1) (#12)",
        "Merge pull request #13 from me/1-2-logout",
        "wip: reset, half done (1-3)",
        "docs: reset steps (1-3 of 3) (#16)",
        "feat: export (2-1) (#14)",
        "Merge branch '2-2-import' into 'main'",
        "feat: tidy (11-1) (#15)",
        "Merged in feature/1-4-cart (pull request #19)",
        "Revert \"feat: login (1-1) (#12)\" (#20)",
    ] {
        r.git(&["commit", "-q", "--allow-empty", "-m", m]);
    }
    let out = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let merged = out["tracker"]["merged"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"));
    let keys: Vec<&str> = merged.iter().map(|m| m["key"].as_str().unwrap()).collect();
    // int-4k7gwd#ac1: squash and merge commits, open stories only; a
    // commit without a pull request number, a number that is not the
    // story's group, a reverted merge, a story with no open key and one
    // named before the tracker was committed do not count.
    assert_eq!(keys, ["1-2-logout", "1-4-cart", "2-2-import"], "{out}");
    // int-4k7gwd#ac2: each names its status and the commit.
    assert_eq!(merged[0]["status"], "in-progress", "{out}");
    assert!(
        merged[0]["commit"]
            .as_str()
            .unwrap()
            .ends_with(" Merge pull request #13 from me/1-2-logout"),
        "{out}"
    );
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--dry-run"]);
        assert!(
            text.contains("tracker may be behind: a merge names 3 stories it has open: 1-2-logout (in-progress) at "),
            "{text}"
        );
    }
    // int-4k7gwd#ac3: statuses still come from the tracker.
    assert_eq!(out["tracker"]["matched"], json!(7), "{out}");
}

/// int-4k7gwd#ac1: a repo with no commits yet has nothing to compare.
#[test]
fn a_repo_with_no_commits_names_no_merges() {
    let r = Repo::new("import-stale-tracker-empty");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: review\n",
    );
    r.put(
        &format!("{IA}/1-1-login.md"),
        "# Story 1.1\n\n## Acceptance Criteria\n\n- it works\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(out["tracker"].get("merged").is_none(), "{out}");
}
