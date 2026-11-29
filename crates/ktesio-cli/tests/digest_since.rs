//! `digest --since` with an early time keeps every built commit: git reads
//! `@N` as a timestamp only when N has more than eight digits.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-since-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
        self.git_at(args, None);
    }
    /// git with the author and committer date set to `date`, when given.
    fn git_at(&self, args: &[&str], date: Option<&str>) {
        let mut c = Command::new("git");
        if let Some(d) = date {
            c.env("GIT_AUTHOR_DATE", d).env("GIT_COMMITTER_DATE", d);
        }
        let o = c.args(args).current_dir(self.root()).output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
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
            .arg("--json")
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

fn built(r: &Repo, since: &str) -> usize {
    let out = r.json(&["digest", "--since", since, "--peek"]);
    out["built"].as_array().map_or(0, Vec::len)
}

/// int-513r4a#ac1: every early `--since`, in seconds or as a date, keeps all
/// eleven built commits.
#[test]
fn early_since_keeps_every_built_commit() {
    let r = Repo::new("early");
    for i in 0..11 {
        std::fs::write(r.root().join(format!("f{i}.txt")), "x\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&[
            "commit",
            "-qm",
            &format!("change {i}\n\nKtesio-Task: tsk-{i:06}"),
        ]);
    }
    for since in ["0", "1970-01-01", "100", "99999999", "946684800"] {
        assert_eq!(built(&r, since), 11, "--since {since}");
    }
}

/// int-513r4a#ac2: a later `--since` still leaves out commits made before it.
#[test]
fn since_leaves_out_older_commits() {
    let r = Repo::new("later");
    for (i, date) in ["2000-01-01T00:00:00 +0000", "2010-01-01T00:00:00 +0000"]
        .iter()
        .enumerate()
    {
        std::fs::write(r.root().join(format!("f{i}.txt")), "x\n").unwrap();
        r.git(&["add", "-A"]);
        r.git_at(
            &[
                "commit",
                "-qm",
                &format!("change {i}\n\nKtesio-Task: tsk-{i:06}"),
            ],
            Some(date),
        );
    }
    assert_eq!(built(&r, "2005-01-01"), 1);
    // 2005-01-01 in unix seconds: the same cut.
    assert_eq!(built(&r, "1104537600"), 1);
    assert_eq!(built(&r, "2020-01-01"), 0);
}
