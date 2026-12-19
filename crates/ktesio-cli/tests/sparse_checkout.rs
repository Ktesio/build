//! What `status` says in a sparse checkout that leaves `.ktesio` out: the
//! records are in git, so nothing is to be shaped again.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo at `repo/<sub>` with one intent, one decision and the skills
    /// of two hosts, all committed.
    fn new(name: &str, sub: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-sparse-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        let at = r.root().join(sub);
        for (rel, text) in [
            ("ktesio.toml", "[index]\nmodel = \"off\"\n"),
            (".gitignore", ".ktesio/cache/\n"),
            ("src/a.rs", "pub fn a() {}\n"),
            ("docs/a.md", "# A\n"),
            (".agents/skills/ktb-build/SKILL.md", "x\n"),
            (".claude/agents/ktb-small.md", "x\n"),
            (
                ".ktesio/intents/int-aaaaaa.md",
                "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Add fees\"\ncreated = \"2026-12-01\"\n+++\n\nac1: a fee is charged.\n",
            ),
            (
                ".ktesio/decisions/dec-aaaaaa.md",
                "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Fees round up\"\ncreated = \"2026-12-01\"\n+++\n\nWhy.\n",
            ),
        ] {
            let p = at.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, c: &mut Command, at: &Path) -> Output {
        let o = c
            .current_dir(at)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TRACE2_EVENT", self.dir.join("trace"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        o
    }
    fn git(&self, args: &[&str]) {
        self.run(Command::new("git").args(args), &self.root());
    }
    /// The `next` of `status` in `at`, its whole reply, and the git
    /// processes it started.
    fn status(&self, at: &Path) -> (String, Value, usize) {
        let trace = self.dir.join("trace");
        let _ = std::fs::remove_file(&trace);
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = self.run(Command::new(bin).args(["status", "--json"]), at);
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let gits = std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("\"event\":\"start\""))
            .count();
        (v["next"]["cmd"].as_str().unwrap().to_string(), v, gits)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const ADD: &str = "git sparse-checkout add .ktesio .agents .claude";

/// int-t3qgk5#ac13: a cone without `.ktesio` gets the command that adds it
/// and the installed skills, no advice to install them again, and no git
/// call more. The command works, and then the intent is next.
#[test]
fn a_cone_without_the_records_says_how_to_add_them() {
    let r = Repo::new("cone", "");
    for set in [
        &[
            "sparse-checkout",
            "set",
            "--cone",
            "--no-sparse-index",
            "src",
        ][..],
        // Whole folders are one index entry then.
        &["sparse-checkout", "set", "--cone", "--sparse-index", "src"],
        &[
            "sparse-checkout",
            "set",
            "--no-cone",
            "--no-sparse-index",
            "/*.toml",
            "/src/",
        ],
    ] {
        r.git(set);
        assert!(!r.root().join(".ktesio/intents").exists(), "{set:?}");
        let (cmd, v, gits) = r.status(&r.root());
        assert_eq!(cmd, ADD, "{set:?}: {v}");
        assert!(v["skills"].is_null(), "{v}");
        assert_eq!(gits, 1, "{set:?}: the scan of tracked files only");
        // A command that indexes makes the folder again, for its cache only.
        std::fs::create_dir_all(r.root().join(".ktesio/cache")).unwrap();
        assert_eq!(r.status(&r.root()).0, ADD, "{set:?}");
        r.git(&ADD.split(' ').skip(1).collect::<Vec<_>>());
        let (cmd, v, _) = r.status(&r.root());
        assert_eq!(cmd, "/ktb-build int-aaaaaa", "{set:?}: {v}");
    }
}

/// int-t3qgk5#ac13: in a linked worktree, and in a folder of a larger repo,
/// where the folders are named from there.
#[test]
fn a_worktree_and_a_subfolder_are_read_too() {
    let r = Repo::new("wt", "pay");
    let wt = r.dir.join("wt");
    r.git(&["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
    let sparse = ["sparse-checkout", "set", "--cone", "pay/src"];
    r.run(Command::new("git").args(sparse), &wt);
    let at = wt.join("pay");
    let (cmd, v, _) = r.status(&at);
    assert_eq!(cmd, ADD, "{v}");
    r.run(Command::new("git").args(ADD.split(' ').skip(1)), &at);
    assert_eq!(r.status(&at).0, "/ktb-build int-aaaaaa");
    // The main checkout has every file.
    assert_eq!(r.status(&r.root().join("pay")).0, "/ktb-build int-aaaaaa");
}

/// A sparse checkout of a repo that has no records yet, and one that was
/// turned off again, get the usual advice.
#[test]
fn a_repo_with_no_records_is_still_shaped() {
    let r = Repo::new("none", "");
    r.git(&["rm", "-rq", ".ktesio"]);
    r.git(&["commit", "-qm", "no records"]);
    r.git(&["sparse-checkout", "set", "--cone", "src"]);
    assert_eq!(r.status(&r.root()).0, "/ktb-shape \"what's left\"");
    r.git(&["sparse-checkout", "disable"]);
    assert_eq!(r.status(&r.root()).0, "/ktb-shape \"what's left\"");
}

/// int-t3qgk5#ac13: under `--sparse-index`, git collapses `.github/` into one
/// sparse directory entry. A Copilot repo still gets `.github/agents` in the
/// hint (with no extra git call), while a non-Copilot GitHub repo with only
/// `.github/workflows` does not.
#[test]
fn sparse_index_handles_github_agents_for_copilot_only() {
    let copilot = Repo::new("copilot", "");
    std::fs::write(
        copilot.root().join("ktesio.toml"),
        "[index]\nmodel = \"off\"\n\n[tiers.copilot]\nfast = { model = \"gpt-5-mini\", effort = \"low\" }\nbalanced = { model = \"claude-sonnet-4\", effort = \"medium\" }\ndeep = { model = \"claude-opus-4\", effort = \"high\" }\n",
    )
    .unwrap();
    let agent = copilot.root().join(".github/agents/ktb-fast.agent.md");
    std::fs::create_dir_all(agent.parent().unwrap()).unwrap();
    std::fs::write(&agent, "x\n").unwrap();
    copilot.git(&["add", "-A"]);
    copilot.git(&["commit", "-qm", "copilot"]);
    copilot.git(&["sparse-checkout", "set", "--cone", "--sparse-index", "src"]);
    let want = format!("{ADD} .github/agents");
    let (cmd, v, gits) = copilot.status(&copilot.root());
    assert_eq!(cmd, want, "{v}");
    assert_eq!(gits, 1, "no extra git spawn");
    copilot.git(&cmd.split(' ').skip(1).collect::<Vec<_>>());
    assert!(agent.is_file());
    assert_eq!(copilot.status(&copilot.root()).0, "/ktb-build int-aaaaaa");

    let gh = Repo::new("ghonly", "");
    let wf = gh.root().join(".github/workflows/ci.yml");
    std::fs::create_dir_all(wf.parent().unwrap()).unwrap();
    std::fs::write(&wf, "name: ci\n").unwrap();
    gh.git(&["add", "-A"]);
    gh.git(&["commit", "-qm", "ci"]);
    gh.git(&["sparse-checkout", "set", "--cone", "--sparse-index", "src"]);
    let (cmd, v, gits) = gh.status(&gh.root());
    assert_eq!(
        cmd, ADD,
        "non-Copilot repo must not add .github/agents: {v}"
    );
    assert_eq!(gits, 1, "no extra git spawn");
}
