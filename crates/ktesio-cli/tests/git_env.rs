//! An inherited `GIT_DIR` or `GIT_WORK_TREE`: one that names another
//! checkout is refused, so nothing is read from or committed to it; the
//! ones git sets for a hook of this checkout work.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    /// Two Ktesio Build repos, `mine` and `other`, each with one commit and
    /// `src/a.txt` edited since.
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-gitenv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Sandbox { dir };
        std::fs::create_dir_all(s.dir.join("home")).unwrap();
        for at in ["mine", "other"] {
            std::fs::create_dir_all(s.dir.join(at).join("src")).unwrap();
            s.git(at, &["init", "-q", "-b", "main"]);
            s.git(at, &["config", "user.email", "t@example.com"]);
            s.git(at, &["config", "user.name", "T"]);
            s.git(at, &["config", "commit.gpgsign", "false"]);
            s.ok(at, &["init", "--host", "claude", "--json"], "", &[]);
            s.put(
                at,
                "ktesio.toml",
                "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\n",
            );
            s.put(at, "src/a.txt", "start\n");
            s.git(at, &["add", "-A"]);
            s.git(at, &["commit", "-qm", "start"]);
            s.put(at, "src/a.txt", "edited\n");
        }
        s
    }
    fn path(&self, rel: &str) -> String {
        self.dir.join(rel).display().to_string()
    }
    fn put(&self, at: &str, rel: &str, text: &str) {
        std::fs::write(self.dir.join(at).join(rel), text).unwrap();
    }
    fn git(&self, at: &str, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.dir.join(at))
            // Not the machine's git settings: signing, hooks, rerere.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    /// Every checkout's HEAD and index.
    fn state(&self, at: &[&str]) -> Vec<String> {
        at.iter()
            .flat_map(|a| {
                [
                    self.git(a, &["rev-parse", "HEAD"]),
                    self.git(a, &["ls-files", "-s"]),
                ]
            })
            .collect()
    }
    fn run(&self, at: &str, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.dir.join(at))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .envs(std::env::var_os("SYSTEMROOT").map(|v| ("SYSTEMROOT", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn ok(&self, at: &str, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Value {
        let o = self.run(at, args, stdin, env);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const VERIFY: &[&str] = &["verify", "fix a", "--json"];
const COMMIT: &[&str] = &["verify", "fix a", "--commit", "--tracked", "--json"];

/// int-t08761#ac7: pointed at another repo, by either variable or both, or
/// at another worktree of this one, verify exits 3 naming the variable and
/// commits nowhere.
#[test]
fn another_checkouts_git_dir_is_refused() {
    let s = Sandbox::new("other");
    s.git("mine", &["worktree", "add", "-q", "-b", "wt", "../linked"]);
    s.put("linked", "src/a.txt", "edited\n");
    let all = ["mine", "other", "linked"];
    let before = s.state(&all);
    let (other, other_git) = (s.path("other"), s.path("other/.git"));
    let (mine_git, mine_index) = (s.path("mine/.git"), s.path("mine/.git/index"));
    let other_index = s.path("other/.git/index");
    let other_objects = s.path("other/.git/objects");
    for (at, env) in [
        ("mine", vec![("GIT_DIR", other_git.as_str())]),
        ("mine", vec![("GIT_WORK_TREE", other.as_str())]),
        (
            "mine",
            vec![
                ("GIT_DIR", other_git.as_str()),
                ("GIT_WORK_TREE", other.as_str()),
            ],
        ),
        ("linked", vec![("GIT_DIR", mine_git.as_str())]),
        ("mine", vec![("GIT_INDEX_FILE", other_index.as_str())]),
        ("linked", vec![("GIT_INDEX_FILE", mine_index.as_str())]),
        ("mine", vec![("GIT_COMMON_DIR", other_git.as_str())]),
        (
            "mine",
            vec![("GIT_OBJECT_DIRECTORY", other_objects.as_str())],
        ),
    ] {
        for args in [VERIFY, COMMIT] {
            let o = s.run(at, args, "", &env);
            let said = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(3), "{at} {env:?} {args:?}: {said}");
            assert!(said.contains(env[0].0), "{env:?}: {said}");
            assert_eq!(s.state(&all), before, "{at} {env:?} {args:?}");
        }
    }
}

/// int-t08761#ac7: a slice's revert commit goes nowhere else either.
#[test]
fn a_revert_is_not_committed_to_another_repo() {
    let s = Sandbox::new("revert");
    let p = s.ok(
        "mine",
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Change a", "files": ["src/a.txt"]}]}).to_string(),
        &[],
    );
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = s.ok("mine", &["verify", t, "--commit", "--json"], "", &[]);
    let (slice, sha) = (p["slice"].as_str().unwrap(), v["sha"].as_str().unwrap());
    // The other repo holds the same commit, clean: only the check stops it.
    s.git("other", &["fetch", "-q", "../mine", "main"]);
    s.git("other", &["reset", "-q", "--hard", "FETCH_HEAD"]);
    let before = s.state(&["mine", "other"]);
    let (dir, tree) = (s.path("other/.git"), s.path("other"));
    let o = s.run(
        "mine",
        &["plan", "--close", slice, "--revert", sha, "--json"],
        "",
        &[("GIT_DIR", &dir), ("GIT_WORK_TREE", &tree)],
    );
    let said = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{said}");
    assert!(said.contains("GIT_DIR"), "{said}");
    assert_eq!(s.state(&["mine", "other"]), before, "{said}");
}

/// int-t08761#ac7: the variables may name this checkout, or the only repo
/// there is: a work tree with no `.git`, its git dir kept elsewhere.
#[test]
fn this_checkouts_own_git_dir_works() {
    let s = Sandbox::new("own");
    s.git("mine", &["worktree", "add", "-q", "-b", "wt", "../linked"]);
    s.put("linked", "src/a.txt", "edited\n");
    let linked = s.git("linked", &["rev-parse", "--absolute-git-dir"]);
    for (at, dir) in [("mine", ".git"), ("linked", linked.as_str())] {
        let v = s.ok(at, COMMIT, "", &[("GIT_DIR", dir)]);
        assert_eq!(v["sha"], s.git(at, &["rev-parse", "HEAD"]), "{v}");
    }
    std::fs::rename(s.dir.join("other/.git"), s.dir.join("apart")).unwrap();
    let (dir, tree) = (s.path("apart"), s.path("other"));
    let v = s.ok(
        "other",
        COMMIT,
        "",
        &[("GIT_DIR", &dir), ("GIT_WORK_TREE", &tree)],
    );
    assert_eq!(v["pass"], true, "{v}");
    assert!(v["sha"].as_str().is_some_and(|x| x.len() >= 40), "{v}");
}

/// int-t08761#ac7: git runs a hook with its own variables set, in a linked
/// worktree too, and `ktb verify` in it answers as it does outside.
#[cfg(unix)]
#[test]
fn verify_runs_in_a_hook() {
    use std::os::unix::fs::PermissionsExt;
    let s = Sandbox::new("hook");
    s.git("mine", &["worktree", "add", "-q", "-b", "wt", "../linked"]);
    s.put("linked", "src/a.txt", "edited\n");
    let hook = s.dir.join("mine/.git/hooks/commit-msg");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\necho \"GIT_DIR=$GIT_DIR\" > '{0}'\nHOME='{1}' KTESIO_NO_UPDATE_CHECK=1 exec '{2}' verify 'fix a' --json >> '{0}' 2>&1\n",
            s.path("said"),
            s.path("home"),
            env!("CARGO_BIN_EXE_ktb")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut set = 0;
    for at in ["mine", "linked"] {
        let o = Command::new("git")
            .args(["commit", "-qam", "by hand"])
            .current_dir(s.dir.join(at))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", s.dir.join("no-config"))
            .output()
            .unwrap();
        let said = std::fs::read_to_string(s.dir.join("said")).unwrap();
        assert!(o.status.success(), "{at}: {said}");
        assert!(said.contains("\"pass\":true"), "{at}: {said}");
        set += usize::from(!said.starts_with("GIT_DIR=\n"));
    }
    assert!(set > 0, "git set GIT_DIR for neither hook");
}

/// int-t08761#ac7: with the root in a subfolder of the repo, `GIT_DIR`
/// alone makes git take that subfolder for the whole work tree. The error
/// says what to set, and with it set the same call works.
#[test]
fn a_root_in_a_subfolder_is_told_to_set_the_work_tree() {
    let s = Sandbox::new("nested");
    // `mine` becomes a folder of a repo around it.
    std::fs::remove_dir_all(s.dir.join("mine/.git")).unwrap();
    std::fs::create_dir(s.dir.join("mono")).unwrap();
    std::fs::rename(s.dir.join("mine"), s.dir.join("mono/pkg")).unwrap();
    s.git("mono", &["init", "-q", "-b", "main"]);
    s.git("mono", &["config", "user.email", "t@example.com"]);
    s.git("mono", &["config", "user.name", "T"]);
    s.git("mono", &["config", "commit.gpgsign", "false"]);
    s.git("mono", &["add", "-A"]);
    s.git("mono", &["commit", "-qm", "start"]);
    s.git("mono", &["worktree", "add", "-q", "-b", "wt", "../linked"]);
    s.put("linked", "pkg/src/a.txt", "again\n");
    let dir = s.git("linked", &["rev-parse", "--absolute-git-dir"]);
    let before = s.state(&["mono", "linked"]);
    let o = s.run("linked/pkg", COMMIT, "", &[("GIT_DIR", &dir)]);
    let said = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(o.status.code(), Some(3), "{said}");
    assert!(!said.contains("another checkout"), "{said}");
    assert_eq!(s.state(&["mono", "linked"]), before, "{said}");
    let top = said
        .split("GIT_WORK_TREE='")
        .nth(1)
        .and_then(|t| t.split('\'').next())
        .unwrap_or_else(|| panic!("nothing to set: {said}"));
    let v = s.ok(
        "linked/pkg",
        COMMIT,
        "",
        &[("GIT_DIR", &dir), ("GIT_WORK_TREE", top)],
    );
    assert_eq!(v["sha"], s.git("linked", &["rev-parse", "HEAD"]), "{v}");
    assert_eq!(s.git("linked", &["show", "HEAD:pkg/src/a.txt"]), "again");
}

/// int-t08761#ac7: `git commit -a` gives its hooks the index of its own
/// checkout by full path. Verify run from one in another repo takes nothing
/// from it, and the hook's own commit is whole.
#[cfg(unix)]
#[test]
fn a_hooks_index_is_not_another_repos() {
    use std::os::unix::fs::PermissionsExt;
    let s = Sandbox::new("index");
    let hook = s.dir.join("other/.git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\ncd '{0}' && HOME='{1}' KTESIO_NO_UPDATE_CHECK=1 '{2}' verify 'fix a' --commit --tracked --json > '{3}' 2>&1\nexit 0\n",
            s.path("mine"),
            s.path("home"),
            env!("CARGO_BIN_EXE_ktb"),
            s.path("said")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let before = s.state(&["mine"]);
    s.git("other", &["commit", "-qam", "by hand"]);
    let said = std::fs::read_to_string(s.dir.join("said")).unwrap();
    assert!(said.contains("GIT_INDEX_FILE"), "{said}");
    assert_eq!(s.state(&["mine"]), before, "{said}");
    s.git("other", &["fsck"]);
}

/// int-t08761#ac7: `sync` and `ktb run` read nothing from another checkout
/// either: no agent starts, and the index and the moves mark stay.
#[cfg(unix)]
#[test]
fn a_run_or_sync_is_not_pointed_elsewhere() {
    let s = Sandbox::new("run");
    let started = s.dir.join("started");
    s.put(
        "mine",
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n\n[run]\ncmd = \"cat >/dev/null; echo x >>'{}'\"\n\n[[status]]\nname = \"todo\"\non = {{ committed = \"done\" }}\n[[status]]\nname = \"done\"\ndone = true\n",
            started.display()
        ),
    );
    s.git("mine", &["commit", "-qam", "statuses"]);
    s.ok("mine", &["sync", "--json"], "", &[]);
    s.ok(
        "mine",
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Change a", "files": ["src/a.txt"]}]}).to_string(),
        &[],
    );
    let mark = || std::fs::read_to_string(s.dir.join("mine/.ktesio/cache/moved")).unwrap();
    let before = mark();
    let dir = s.path("other/.git");
    for args in [&["sync", "--json"][..], &["run", "--json"]] {
        let o = s.run("mine", args, "", &[("GIT_DIR", &dir)]);
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        assert!(
            !o.status.success() && said.contains("GIT_DIR"),
            "{args:?}: {said}"
        );
        assert!(!started.exists(), "{args:?}: {said}");
        assert_eq!(mark(), before, "{args:?}: {said}");
    }
}

/// int-t08761#ac7, int-t08761#ac17: a cloned cache is not vetted by what
/// another repo's git says of it: the commands refuse, leave it unmarked,
/// and the next clean one moves it aside.
#[test]
fn a_cloned_cache_is_not_vetted_by_another_repo() {
    let s = Sandbox::new("cache");
    s.ok("mine", &["sync", "--json"], "", &[]);
    s.git("mine", &["add", "-f", ".ktesio/cache/index.db"]);
    s.git("mine", &["commit", "-qm", "a cache"]);
    s.git("", &["clone", "-q", "mine", "clone"]);
    let cache = s.dir.join("clone/.ktesio/cache");
    let (dir, index) = (s.path("other/.git"), s.path("other/.git/index"));
    for env in [("GIT_INDEX_FILE", &index), ("GIT_DIR", &dir)] {
        let env = [(env.0, env.1.as_str())];
        for args in [&["recall", "--text", "a", "--json"][..], &["status"]] {
            s.run("clone", args, "", &env);
            assert!(
                cache.join("index.db").exists() && !cache.join("index.db.vetted").exists(),
                "{env:?} {args:?}: vetted or moved"
            );
        }
        let o = s.run("clone", &["recall", "--text", "a", "--json"], "", &env);
        let said = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(3), "{said}");
        assert!(said.contains(env[0].0), "{said}");
    }
    s.ok("clone", &["recall", "--text", "a", "--json"], "", &[]);
    assert!(cache.join("index.db.from-git").exists());
}
