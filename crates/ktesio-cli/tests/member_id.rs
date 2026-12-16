//! A checkout keeps its member id, and the counts it shared, when its cache
//! is deleted.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ktesio_store::Store;
use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-member-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.ktesio", "home"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        let put = |rel: &str, text: &str| std::fs::write(r.root().join(rel), text).unwrap();
        put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        put(".ktesio/.gitignore", "cache/\n");
        put("a.rs", "pub fn alpha() {}\n");
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.commit("start");
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    fn git(&self, args: &[&str]) {
        self.git_in(&self.root(), args);
    }
    fn git_in(&self, cwd: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    /// `ktb share`: the member and the path of its file.
    fn share(&self, cwd: &Path) -> (String, PathBuf) {
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(["share", "--json"])
            .current_dir(cwd)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let s = |k: &str| v[k].as_str().unwrap().to_string();
        (s("member"), cwd.join(s("path")))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Outcomes of fast feature tasks, as `verify` records them.
fn outcomes(root: &Path, n: usize) {
    let s = Store::open(root).unwrap();
    for _ in 0..n {
        s.conn
            .execute(
                "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms,
                 retries, slice, sha, planning, usd)
                 VALUES(0, 'tsk-aaaaaa', 'feature', 'fast', 1, 1, 1000, 0, 1, 0, '', '', 0, 0.25)",
                [],
            )
            .unwrap();
    }
}

fn files(root: &Path) -> usize {
    std::fs::read_dir(root.join(".ktesio/learned"))
        .unwrap()
        .count()
}

/// int-t3qgk5#ac11: after `git clean -fdx`, `share` writes the same file,
/// and adds to the counts in it.
#[test]
fn a_deleted_cache_keeps_the_member_and_its_counts() {
    let r = Repo::new("clean");
    outcomes(&r.root(), 4);
    let (me, file) = r.share(&r.root());
    assert!(std::fs::read_to_string(&file).unwrap().contains("n = 4\n"));
    r.commit("share");

    r.git(&["clean", "-fdxq"]);
    assert!(!r.root().join(".ktesio/cache").exists());
    let before = std::fs::read_to_string(&file).unwrap();
    assert_eq!(r.share(&r.root()), (me.clone(), file.clone()));
    assert_eq!(files(&r.root()), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);

    outcomes(&r.root(), 3);
    for _ in 0..2 {
        assert_eq!(r.share(&r.root()).0, me);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("n = 7\nfirst = 7\ntokens = 7000\n"), "{text}");
    }
}

/// int-t3qgk5#ac11: a linked worktree has its own run state, so its own id
/// and file: two branches never change the same one.
#[test]
fn a_linked_worktree_keeps_an_id_of_its_own() {
    let r = Repo::new("worktree");
    outcomes(&r.root(), 4);
    let (main, _) = r.share(&r.root());
    r.commit("share");
    let wt = r.dir.join("wt");
    r.git(&["worktree", "add", "-q", wt.to_str().unwrap()]);
    let (own, _) = r.share(&wt);
    assert_ne!(own, main);
    assert_eq!(files(&wt), 2);
    r.git_in(&wt, &["clean", "-fdxq"]);
    assert_eq!(r.share(&wt).0, own);
    assert_eq!(r.share(&r.root()).0, main);
}

/// int-t3qgk5#ac11: the run state's id wins over the git dir's, which then
/// follows it, and text that is no member id is never a file name.
#[test]
fn the_run_state_id_wins() {
    let r = Repo::new("both");
    let (me, _) = r.share(&r.root());
    let kept = r.root().join(".git/ktesio-member");
    std::fs::write(&kept, "mbr-zzzzzz\n").unwrap();
    assert_eq!(r.share(&r.root()).0, me);
    assert_eq!(std::fs::read_to_string(&kept).unwrap().trim(), me);

    std::fs::write(&kept, "../../mine\n").unwrap();
    r.git(&["clean", "-fdxq"]);
    let (new, _) = r.share(&r.root());
    assert!(new.starts_with("mbr-"), "{new}");
    assert_eq!(std::fs::read_to_string(&kept).unwrap().trim(), new);
}
