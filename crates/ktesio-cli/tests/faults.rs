//! What `ktb` does when git can't answer. A fake `git` first on PATH fails,
//! stalls or is missing; [`ROWS`] lists command, fault and what must hold.
//! A new case is one row; a new kind of repo state is one [`Scene`].
//!
//! On every row: no check passes from the cache on a broken tree, a reply
//! that says `done` to a commit names its sha, a refusal leaves HEAD and
//! the index as they were, and the same command passes once git is back.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// What git does.
#[derive(Clone, Copy, Debug)]
enum Fault {
    /// Every call exits 128, as git does in a checkout it calls unsafe.
    Fail,
    /// Only the calls whose arguments match this shell pattern.
    FailOn(&'static str),
    /// The same, once a call to this subcommand was made.
    FailAfter(&'static str, &'static str),
    /// The real git, told the checkout is another user's.
    Owner,
    /// No git on PATH.
    Missing,
    /// macOS with no developer tools: Apple's git says so and exits 1.
    Xcrun,
    /// Every call takes this many seconds (2 at most).
    Slow(&'static str),
    /// The real git, whose `core.fsmonitor` hook never answers, with 2 s
    /// to a call.
    Hook,
    /// `git status` takes the index lock and ends on SIGKILL only, with
    /// 2 s to a call.
    Stuck,
    /// Only the calls that match this shell pattern never answer, with 2 s
    /// to a call.
    HangOn(&'static str),
}
use Fault::*;

/// The state of the repo a command runs in. `src/a.txt` is edited in each.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// Work no plan names.
    Free,
    /// A planned task with an acceptance check; `src/b.txt`, a sibling
    /// task's, is staged.
    Planned,
    /// The same task, whose edit names a new file it doesn't own.
    Import,
    /// The same task, committed by hand with its trailer.
    Landed,
    /// The same task, in a repo whose statuses move on a commit.
    Moves,
    /// A merge stopped on a conflict in `src/c.txt`, its markers still in.
    Merge,
    /// One intent's decision, new, and nothing else.
    Records,
    /// The same decision over `src/`, committed.
    Committed,
    /// The same, in a checkout nothing was indexed in.
    Unsynced,
    /// AGENTS.md without its Ktesio Build block.
    Agents,
    /// A branch whose last commit carries a task this checkout never planned.
    Elsewhere,
    /// An assumption with one commit built on it.
    Assumed,
    /// The planned task in a sparse checkout, its staged `src/d.rs` outside
    /// what is checked out.
    Sparse,
    /// The planned task, its cache copied from elsewhere: not vetted yet.
    Unvetted,
}
use Scene::*;

/// What must hold.
#[derive(Clone, Copy, Debug)]
enum Want {
    /// Exit 3 with these words on stderr.
    Env(&'static str),
    /// It passes, and every check ran.
    Uncached,
    /// It passes and names the new HEAD.
    Sha,
    /// Exit 0 with these words in the reply.
    Says(&'static str),
}
use Want::*;

const OWNER: &str = "detected dubious ownership";
const SAFE: &str = "git config --global --add safe.directory";
const NO_GIT: &str = "git is not on PATH";
const HANGS: &str = "no answer in 2 s, so it was stopped; a `core.fsmonitor` hook";
const VERIFY: &[&str] = &["verify", "TASK"];
const COMMIT: &[&str] = &["verify", "TASK", "--commit", "--tracked"];
const TASK_COMMIT: &[&str] = &["verify", "TASK", "--commit"];
const CHECK: &[&str] = &["check", "--all"];
const CONFIRM: &[&str] = &["check", "--confirm", "dec-aaaaaa"];
const DIGEST: &[&str] = &["digest", "--peek"];
const REJECT: &[&str] = &["reject", "asm-aaaaaa", "--revert"];
const PLAN: &[&str] = &["plan"];
const STATUS: &[&str] = &["status"];
const SYNC: &[&str] = &["sync"];
const PACK: &[&str] = &["pack", "change a"];
const RECALL: &[&str] = &["recall", "--text", "change a"];

/// `TASK` stands for the scene's task id, or free text.
const ROWS: &[(&[&str], Scene, Fault, Want)] = &[
    // Git answers nothing.
    (VERIFY, Free, Fail, Env(OWNER)),
    (VERIFY, Free, Owner, Env(SAFE)),
    (VERIFY, Free, Missing, Env(NO_GIT)),
    (VERIFY, Free, Xcrun, Env("xcode-select --install")),
    (VERIFY, Free, Slow("0.2"), Uncached),
    (COMMIT, Free, Fail, Env(OWNER)),
    (COMMIT, Free, Owner, Env(OWNER)),
    (COMMIT, Free, Missing, Env(NO_GIT)),
    (COMMIT, Free, Xcrun, Env("xcode-select --install")),
    (COMMIT, Free, Slow("0.2"), Sha),
    (VERIFY, Planned, Fail, Env(OWNER)),
    (TASK_COMMIT, Planned, Fail, Env(OWNER)),
    (TASK_COMMIT, Planned, Missing, Env(NO_GIT)),
    (CHECK, Planned, Owner, Env(SAFE)),
    (CHECK, Planned, Missing, Env(NO_GIT)),
    (CHECK, Planned, Xcrun, Env("xcode-select --install")),
    (DIGEST, Planned, Owner, Env(SAFE)),
    (PLAN, Free, Owner, Env(SAFE)),
    (PLAN, Free, Missing, Env(NO_GIT)),
    (STATUS, Planned, Owner, Says(SAFE)),
    (STATUS, Planned, Missing, Says(NO_GIT)),
    (STATUS, Planned, Xcrun, Says("xcode-select --install")),
    (SYNC, Planned, Owner, Says(SAFE)),
    (SYNC, Planned, Missing, Says(NO_GIT)),
    (SYNC, Planned, FailOn(" ls-files "), Says(OWNER)),
    (PACK, Planned, Owner, Says(SAFE)),
    (RECALL, Planned, Owner, Says(SAFE)),
    (RECALL, Planned, Missing, Says(NO_GIT)),
    (SYNC, Unsynced, Owner, Says("nothing is indexed")),
    (PACK, Unsynced, Owner, Env(SAFE)),
    (PACK, Unsynced, Missing, Env(NO_GIT)),
    (RECALL, Unsynced, Owner, Env(SAFE)),
    (RECALL, Unsynced, Xcrun, Env("xcode-select --install")),
    // Git hangs.
    (STATUS, Planned, Hook, Env(HANGS)),
    (SYNC, Planned, Hook, Env(HANGS)),
    (CHECK, Planned, Hook, Env(HANGS)),
    (VERIFY, Planned, Hook, Env(HANGS)),
    (VERIFY, Planned, Stuck, Env(HANGS)),
    // One read fails.
    (VERIFY, Free, FailOn(" status "), Env(OWNER)),
    (VERIFY, Free, FailOn(" diff --raw "), Uncached),
    (COMMIT, Free, FailOn(" diff --raw "), Sha),
    (VERIFY, Free, FailOn(" rev-parse* HEAD "), Env(OWNER)),
    (COMMIT, Free, FailAfter("commit", " rev-parse* HEAD "), Sha),
    (TASK_COMMIT, Planned, FailOn(" --name-only "), Env(OWNER)),
    (TASK_COMMIT, Planned, FailOn(" --name-status "), Env(OWNER)),
    (TASK_COMMIT, Planned, FailOn(" write-tree "), Env(OWNER)),
    (TASK_COMMIT, Planned, FailOn(" grep "), Env(OWNER)),
    // A path out of a sparse checkout is not asked to go: older gits drop
    // it from the commit then.
    (TASK_COMMIT, Sparse, FailOn(" rm "), Sha),
    (TASK_COMMIT, Import, FailOn(" diff* -U0 "), Env(OWNER)),
    (TASK_COMMIT, Landed, FailOn(" log "), Env(OWNER)),
    (TASK_COMMIT, Moves, FailOn(" log* HEAD "), Env(OWNER)),
    (COMMIT, Merge, FailOn(" --git-dir "), Env(OWNER)),
    (COMMIT, Merge, FailOn(" diff* MERGE_HEAD "), Env(OWNER)),
    (COMMIT, Merge, FailOn(" ls-files -u "), Env(OWNER)),
    (COMMIT, Records, FailOn(" ls-tree "), Env(OWNER)),
    (VERIFY, Agents, FailOn("AGENTS.md "), Env(OWNER)),
    (VERIFY, Elsewhere, FailOn(" log "), Env(OWNER)),
    (CHECK, Records, FailOn(" log --since"), Env(OWNER)),
    (CONFIRM, Committed, FailOn(" log --since"), Env(OWNER)),
    (DIGEST, Free, FailOn(" log "), Env(OWNER)),
    (PLAN, Free, FailOn(" --others "), Env(OWNER)),
    (REJECT, Assumed, FailOn(" log "), Env(OWNER)),
    (REJECT, Assumed, FailOn(" status "), Env(OWNER)),
    (SYNC, Moves, FailOn(" -- .ktesio/intents "), Says(OWNER)),
    (RECALL, Unvetted, Hook, Env(HANGS)),
    (RECALL, Unvetted, Owner, Env(SAFE)),
    (PACK, Unvetted, Missing, Env(NO_GIT)),
    (TASK_COMMIT, Unvetted, Xcrun, Env("xcode-select --install")),
    (STATUS, Planned, FailOn(" log "), Says(OWNER)),
];

/// What `plan` is given.
const PLAN_IN: &str = r#"{"tasks": [{"goal": "Change b", "files": ["src/b.txt"]}]}"#;

/// A command under a fault answers within this, whatever it answers.
const LIMIT: Duration = Duration::from_secs(60);

const MOVES: &str = "\n[[status]]\nname = \"todo\"\non = { committed = \"doing\" }\n\
    [[status]]\nname = \"doing\"\nactive = true\n[[status]]\nname = \"done\"\ndone = true\n";

struct Repo {
    dir: PathBuf,
    /// The scene's task id, or free text.
    task: String,
}

impl Repo {
    /// A git repo with one commit, whose one check is that the first line
    /// of `src/a.txt` is not BROKEN. `statuses` goes into `ktesio.toml`.
    fn new(name: &str, statuses: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-faults-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "shim", "bare"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo {
            dir,
            task: "tidy a".into(),
        };
        r.write_shim();
        // All a check needs, and no git.
        std::os::unix::fs::symlink("/bin/sh", r.dir.join("bare/sh")).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        r.put(
            "ktesio.toml",
            &format!(
                "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"read -r l < src/a.txt && test \\\"$l\\\" != BROKEN\"]\n{statuses}"
            ),
        );
        r.put("src/a.txt", "start\n");
        r.put("src/c.txt", "start\n");
        r.put("src/d.rs", "start\n");
        r.commit("start");
        r
    }

    fn scene(name: &str, scene: Scene) -> Repo {
        let mut r = Repo::new(name, if scene == Moves { MOVES } else { "" });
        match scene {
            Free => {}
            Planned | Import | Landed | Moves | Sparse | Unvetted => {
                r.put(
                    ".ktesio/intents/int-aaaaaa.md",
                    "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Change a\"\ncreated = \"2026-01-01\"\ntags = [\"status-todo\"]\n+++\n\nWhy.\n\nac1: a is changed\n",
                );
                r.commit("intent");
                let p = r.ok(
                    &["plan", "--json"],
                    &json!({"intent": "int-aaaaaa", "tasks": [
                        {"goal": "Set up", "files": ["src/setup.txt"]},
                        {"goal": "Change a", "files": ["src/a.txt", "src/d.rs", "tests/a.rs"],
                         "acs": ["int-aaaaaa#ac1"], "depends": [0]},
                        {"goal": "Change b", "files": ["src/b.txt"], "depends": [0]}
                    ]})
                    .to_string(),
                );
                r.task = p["tasks"][1]["id"].as_str().unwrap().into();
                r.put("tests/a.rs", "// int-aaaaaa#ac1\n");
            }
            Merge => {
                r.git(&["checkout", "-qb", "side"]);
                r.put("src/c.txt", "side\n");
                r.git(&["commit", "-qam", "side"]);
                r.git(&["checkout", "-q", "-"]);
                r.put("src/c.txt", "main\n");
                r.git(&["commit", "-qam", "main"]);
            }
            Records | Committed | Unsynced => {
                r.put(
                    ".ktesio/intents/int-aaaaaa.md",
                    "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Change a\"\ncreated = \"2026-01-01\"\n+++\n\nWhy.\n\nac1: a is changed\n",
                );
                r.commit("intent");
            }
            Elsewhere => {
                r.git(&["branch", "-f", "main"]);
                r.git(&["checkout", "-qb", "work"]);
            }
            Assumed => r.put(
                ".ktesio/assumptions/asm-aaaaaa.md",
                "+++\nid = \"asm-aaaaaa\"\nkind = \"assumption\"\ntitle = \"A is plain\"\ncreated = \"2026-01-01\"\nconfidence = 0.5\nleash = 3\n+++\n\nIt is.\n",
            ),
            Agents => {}
        }
        r.put("src/a.txt", "edited\n");
        match scene {
            Planned | Moves | Unvetted => {
                r.put("src/b.txt", "the sibling's\n");
                r.git(&["add", "src/b.txt"]);
                if scene == Unvetted {
                    let vetted = r.root().join(".ktesio/cache/index.db.vetted");
                    std::fs::write(vetted, "0:0").unwrap();
                }
            }
            Sparse => {
                r.put("src/d.rs", "edited\n");
                r.git(&["add", "src/d.rs"]);
                r.git(&["update-index", "--skip-worktree", "src/d.rs"]);
                std::fs::remove_file(r.root().join("src/d.rs")).unwrap();
            }
            Import => {
                r.put("src/d.rs", "import \"./helper\"\n");
                r.put("src/helper.rs", "new\n");
            }
            Landed => {
                r.git(&["add", "-A"]);
                let msg = format!("Change a\n\nKtesio-Task: {}", r.task);
                r.git(&["commit", "-qm", &msg]);
            }
            Merge => {
                r.git(&["commit", "-qam", "a"]);
                let o = r.git_out(&["merge", "-q", "--no-commit", "side"]);
                assert!(!o.status.success(), "the merge stops on c.txt");
            }
            Records | Committed | Unsynced => {
                r.put("src/a.txt", "start\n");
                r.put(
                    ".ktesio/decisions/dec-aaaaaa.md",
                    "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Keep a\"\ncreated = \"2026-01-01\"\nlinks = [\"implements:int-aaaaaa\"]\npaths = [\"src/\"]\n+++\n\nKeep it.\n",
                );
                r.git(&["add", "-A"]);
                if scene != Records {
                    r.git(&["commit", "-qm", "decision"]);
                }
                if scene == Unsynced {
                    std::fs::remove_dir_all(r.root().join(".ktesio/cache")).unwrap();
                }
            }
            Elsewhere => {
                r.task = "tsk-aaaaaa".into();
                r.git(&["add", "-A"]);
                r.git(&[
                    "commit",
                    "-qm",
                    "Change a\n\nKtesio-Task: tsk-aaaaaa\nKtesio-Slice: slc-aaaaaa",
                ]);
                r.put("src/a.txt", "fixed\n");
            }
            Assumed => {
                r.git(&["add", "-A"]);
                r.git(&["commit", "-qm", "Change a\n\nKtesio-Assumption: asm-aaaaaa"]);
            }
            Agents => r.put("AGENTS.md", "# Mine\n"),
            Free => {}
        }
        r
    }

    /// `shim/git`: the fault the environment names, or the real git.
    fn write_shim(&self) {
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("git"))
            .find(|p| p.is_file())
            .expect("git on PATH");
        let shim = self.dir.join("shim/git");
        std::fs::write(
            &shim,
            format!(
                r#"#!/bin/sh
all=" $* "
case "$FAULT" in
hang)
    case "$all" in *$FAULT_ON*)
        echo $$ >>"$0.pids"
        exec sleep 300
        ;;
    esac
    ;;
stuck)
    case "$all" in *" status "*)
        trap '' TERM
        : >"$2/.git/index.lock"
        echo $$ >>"$0.pids"
        while :; do sleep 1; done
        ;;
    esac
    ;;
slow) sleep "$FAULT_ON" ;;
xcrun)
    echo "xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), missing xcrun" >&2
    exit 1
    ;;
fail)
    if [ -z "$FAULT_AFTER" ] || [ -e "$0.armed" ]; then
        case "$all" in
        *$FAULT_ON*)
            echo "fatal: detected dubious ownership in repository at '/r'" >&2
            exit 128
            ;;
        esac
    fi
    case "$all" in *" $FAULT_AFTER "*) : >"$0.armed" ;; esac
    ;;
esac
exec '{}' "$@"
"#,
                real.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A file monitor that hangs in a child of its own.
        let hook = self.dir.join("shim/hook");
        let text = "#!/bin/sh\nsleep 300 &\necho \"$$\n$!\" >>\"$(dirname \"$0\")/git.pids\"\nwait\necho late\n";
        std::fs::write(&hook, text).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// [`Repo::hung`] once what was killed had 10 s to be reaped: until
    /// then a busy machine still lists it.
    fn still_hung(&self) -> Vec<String> {
        let t0 = Instant::now();
        loop {
            let left = self.hung();
            if left.is_empty() || t0.elapsed() > Duration::from_secs(10) {
                return left;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Those of the hanging gits and hooks still there.
    fn hung(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("shim/git.pids"))
            .unwrap_or_default()
            .lines()
            .filter(|pid| {
                let o = Command::new("kill").args(["-0", pid]).output().unwrap();
                o.status.success()
            })
            .map(str::to_string)
            .collect()
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git_out(&self, args: &[&str]) -> Output {
        Command::new("git")
            .args(args)
            .current_dir(self.root())
            // Nor the machine's settings here: signing, hooks, rerere.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
            .output()
            .unwrap()
    }
    fn git(&self, args: &[&str]) -> String {
        let o = self.git_out(args);
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// HEAD and what is staged.
    fn state(&self) -> (String, String) {
        (
            self.git(&["rev-parse", "HEAD"]),
            self.git(&["ls-files", "-s"]),
        )
    }

    /// `ktb` with git faulty when `fault` says so.
    fn cmd(&self, args: &[&str], fault: Option<Fault>) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = match fault {
            Some(Missing) => self.dir.join("bare").display().to_string(),
            _ => format!(
                "{}:{}:{}",
                self.dir.join("shim").display(),
                Path::new(bin).parent().unwrap().display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        };
        let hook = self.dir.join("shim/hook").display().to_string();
        let env: Vec<(&str, &str)> = match fault {
            None | Some(Missing) => vec![],
            Some(Fail) => vec![("FAULT", "fail")],
            Some(Xcrun) => vec![("FAULT", "xcrun")],
            Some(FailOn(on)) => vec![("FAULT", "fail"), ("FAULT_ON", on)],
            Some(FailAfter(after, on)) => {
                let _ = std::fs::remove_file(self.dir.join("shim/git.armed"));
                vec![("FAULT", "fail"), ("FAULT_ON", on), ("FAULT_AFTER", after)]
            }
            Some(Owner) => vec![("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")],
            Some(Slow(s)) => vec![("FAULT", "slow"), ("FAULT_ON", s)],
            Some(Hook) => vec![
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
                ("GIT_CONFIG_VALUE_0", &hook),
                ("KTESIO_GIT_TIMEOUT_S", "2"),
            ],
            Some(Stuck) => vec![("FAULT", "stuck"), ("KTESIO_GIT_TIMEOUT_S", "2")],
            Some(HangOn(on)) => vec![
                ("FAULT", "hang"),
                ("FAULT_ON", on),
                ("KTESIO_GIT_TIMEOUT_S", "2"),
            ],
        };
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Not the machine's git settings: GitHub's Ubuntu image trusts every
            // folder there, so git would refuse none.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .envs(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }

    /// Run `ktb`, with git faulty when `fault` says so.
    fn run(&self, args: &[&str], stdin: &str, fault: Option<Fault>) -> Output {
        use std::io::Write;
        let mut child = self.cmd(args, fault).spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin, None);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        reply(&o)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The JSON reply; null when there is none.
fn reply(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
}

/// Whether a check was answered from the cache.
fn cached(v: &Value) -> bool {
    v["ran"]
        .as_array()
        .is_some_and(|r| r.iter().any(|c| c["cached"] == true))
}

/// Runs one row and returns what did not hold.
fn check_row(n: usize, (args, scene, fault, want): (&[&str], Scene, Fault, Want)) -> Vec<String> {
    let r = Repo::scene(&format!("row{n}"), scene);
    let mut args: Vec<&str> = args
        .iter()
        .map(|a| if *a == "TASK" { r.task.as_str() } else { a })
        .collect();
    args.push("--json");
    let mut bad = Vec::new();
    if scene == Free {
        // A pass on a good tree, with and without the fault, then a break:
        // neither pass may answer for it.
        let plain = ["verify", r.task.as_str(), "--json"];
        for f in [None, Some(fault), Some(fault)] {
            r.run(&plain, "", f);
        }
        r.put("src/a.txt", "BROKEN\n");
        let v = reply(&r.run(&plain, "", Some(fault)));
        if v["pass"] == true || cached(&v) {
            bad.push(format!("a broken tree passed: {v}"));
        }
        r.put("src/a.txt", "edited again\n");
    }
    let before = r.state();
    let t0 = Instant::now();
    let stdin = if args[0] == "plan" { PLAN_IN } else { "" };
    let o = r.run(&args, stdin, Some(fault));
    if t0.elapsed() > LIMIT {
        bad.push(format!("answered after {:?}", t0.elapsed()));
    }
    if matches!(fault, Hook | Stuck | HangOn(_)) && !r.dir.join("shim/git.pids").exists() {
        bad.push("nothing hung".into());
    }
    let hung = r.still_hung();
    if !hung.is_empty() {
        bad.push(format!("still running: {hung:?}"));
    }
    if r.root().join(".git/index.lock").exists() {
        bad.push("index.lock was left".into());
    }
    let (code, v) = (o.status.code(), reply(&o));
    let said = format!("exit {code:?}: {v}{}", String::from_utf8_lossy(&o.stderr));
    let commit = args.contains(&"--commit");
    if commit && v["next"] == "done" && v["sha"].as_str().is_none_or(str::is_empty) {
        bad.push(format!("done with no sha: {said}"));
    }
    match want {
        Env(words) => {
            if code != Some(3) || !String::from_utf8_lossy(&o.stderr).contains(words) {
                bad.push(format!("not exit 3 saying {words:?}: {said}"));
            }
            if r.state() != before {
                bad.push(format!("HEAD or the index moved: {said}"));
            }
        }
        Uncached => {
            if code != Some(0) || v["pass"] != true || cached(&v) {
                bad.push(format!("not a pass whose checks all ran: {said}"));
            }
        }
        Says(words) => {
            if code != Some(0) || !v.to_string().contains(words) {
                bad.push(format!("not exit 0 saying {words:?}: {said}"));
            }
        }
        Sha => {
            if code != Some(0) || v["sha"] != r.state().0 || r.state().0 == before.0 {
                bad.push(format!("the commit is not named: {said}"));
            }
        }
    }
    // Git is back: the refusal cost the work nothing.
    if matches!(want, Env(_)) && !matches!(scene, Merge | Agents | Import) {
        let o = r.run(&args, stdin, None);
        if !o.status.success() {
            bad.push(format!(
                "still refused with git back: {}{}",
                reply(&o),
                String::from_utf8_lossy(&o.stderr)
            ));
        }
    }
    bad.iter()
        .map(|b| format!("{args:?} on {scene:?} under {fault:?}: {b}"))
        .collect()
}

/// int-t08761#ac1, int-t08761#ac2, int-t08761#ac4, int-t08761#ac8, int-t08761#ac12, int-t08761#ac15: every row of
/// the table holds, four at a time.
#[test]
fn every_command_holds_under_its_fault() {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(row) = ROWS.get(n) else { break };
                    let b = check_row(n, *row);
                    bad.lock().unwrap().extend(b);
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}

/// int-t08761#ac3: before the first commit there is no HEAD to read, and
/// that is no failure: a pass is cached, an edit drops it, and the first
/// commit is made.
#[test]
fn a_repo_with_no_commit_verifies_as_before() {
    let r = Repo::new("unborn", "");
    r.git(&["update-ref", "-d", "HEAD"]);
    assert!(!r.git_out(&["rev-parse", "HEAD"]).status.success());
    let verify = ["verify", "start", "--json"];
    assert!(!cached(&r.ok(&verify, "")));
    assert!(cached(&r.ok(&verify, "")), "a pass is still cached");
    r.put("src/a.txt", "BROKEN\n");
    let v = reply(&r.run(&verify, "", None));
    assert_eq!(v["pass"], false, "{v}");
    r.put("src/a.txt", "good\n");
    let v = r.ok(&["verify", "start", "--commit", "--tracked", "--json"], "");
    assert_eq!(v["sha"], r.state().0, "{v}");
}

/// int-t08761#ac3: with no commit yet nothing is built, which is no
/// failure of git: `status` has none to tell, and an intent moves.
#[test]
fn a_repo_with_no_commit_has_nothing_built() {
    let r = Repo::new(
        "unbuilt",
        "\n[[status]]\nname = \"todo\"\non = { deps-done = \"ready\" }\n[[status]]\nname = \"ready\"\n\
         [[status]]\nname = \"done\"\ndone = true\n",
    );
    r.put(
        ".ktesio/intents/int-aaaaaa.md",
        "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Change a\"\ncreated = \"2026-01-01\"\ntags = [\"status-todo\"]\n+++\n\nWhy.\n\nac1: a is changed\n",
    );
    r.git(&["update-ref", "-d", "HEAD"]);
    let v = r.ok(&["status", "--json"], "");
    assert!(v["git"].is_null(), "{v}");
    let v = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-aaaaaa",
            "--state",
            "ready",
            "--json",
        ],
        "",
    );
    assert!(v["path"].is_string(), "{v}");
}

/// int-t08761#ac8: git warns of a `safe.directory` entry it skips, also
/// where another one lets it in: its answers count, "no match" included.
#[test]
fn a_warning_of_a_safe_directory_is_no_refusal() {
    let r = Repo::scene("warns", Planned);
    std::fs::remove_dir_all(r.root().join("tests")).unwrap();
    let top = r.git(&["rev-parse", "--show-toplevel"]);
    std::fs::write(
        r.dir.join("home/.gitconfig"),
        format!("[safe]\n\tdirectory = relative/dir\n\tdirectory = {top}\n"),
    )
    .unwrap();
    let v = reply(&r.run(&["status", "--json"], "", Some(Owner)));
    assert!(v["git"].is_null() && v["next"].is_object(), "{v}");
    let o = r.run(&["verify", &r.task, "--json"], "", Some(Owner));
    let v = reply(&o);
    assert_eq!(v["next"], "retry", "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        v["failure"]
            .as_str()
            .is_some_and(|f| f.starts_with("acceptance checks with no test")),
        "{v}"
    );
}

/// int-t08761#ac3: with no git repo there is nothing to key a pass by: the
/// checks run each time, and a commit that can't be made is said.
#[test]
fn a_folder_with_no_git_runs_its_checks_every_time() {
    let r = Repo::new("nogit", "");
    std::fs::remove_dir_all(r.root().join(".git")).unwrap();
    let verify = ["verify", "tidy a", "--json"];
    for _ in 0..2 {
        let v = r.ok(&verify, "");
        assert!(v["pass"] == true && !cached(&v), "{v}");
    }
    r.put("src/a.txt", "BROKEN\n");
    let v = reply(&r.run(&verify, "", None));
    assert_eq!(v["pass"], false, "{v}");
    r.put("src/a.txt", "good\n");
    let v = r.ok(&["verify", "tidy a", "--commit", "--json"], "");
    assert!(
        v["flags"].to_string().contains("nothing was committed"),
        "{v}"
    );
}

/// One row of `ktb doctor` by name: its state, what it found and the
/// fallback.
fn doctor_row(v: &Value, name: &str) -> (String, String, String) {
    let rows = v["ktesio"].as_array().unwrap_or_else(|| panic!("{v}"));
    let r = rows.iter().find(|r| r["name"] == name);
    let r = r.unwrap_or_else(|| panic!("no {name} row in {v}"));
    let s = |k: &str| r[k].as_str().unwrap_or_default().to_string();
    (s("state"), s("how"), s("fallback"))
}

/// int-t08761#ac9, int-t08761#ac10: a checkout git can't read keeps its
/// index: no file git ignores comes in, no edit is taken, and doctor says
/// why in its `git` and `index` rows. With git back, the edit is synced.
#[test]
fn a_sync_git_refuses_keeps_the_index() {
    let r = Repo::new("kept", "");
    r.put(".gitignore", "gen/\n");
    r.put("gen/x.rs", "pub fn ghost() {}\n");
    r.put("src/e.rs", "pub fn first() {}\n");
    r.commit("code");
    r.put("src/new.rs", "pub fn fresh() {}\n");
    let doctor = ["doctor", "--json"];
    let sync = ["sync", "--json"];
    r.ok(&sync, "");
    let (state, index, _) = doctor_row(&r.ok(&doctor, ""), "index");
    assert_eq!(state, "yes", "{index}");

    r.put("src/e.rs", "pub fn first() {}\npub fn second() {}\n");
    std::fs::remove_file(r.root().join("src/new.rs")).unwrap();
    for (fault, fix) in [
        (Owner, SAFE),
        (Missing, "install git"),
        (Xcrun, "xcode-select --install"),
    ] {
        let o = r.run(&sync, "", Some(fault));
        let v = reply(&o);
        assert_eq!(o.status.code(), Some(0), "{fault:?}: {v}");
        assert!(
            v["files"] == 0 && v["removed"] == 0 && v["records"] == 0,
            "{fault:?}: {v}"
        );
        let said = v["warning"].as_str().unwrap_or_default();
        assert!(
            said.contains("index was kept") && said.contains(fix),
            "{fault:?}: {v}"
        );

        let o = r.run(&doctor, "", Some(fault));
        let v = reply(&o);
        assert_eq!(o.status.code(), Some(3), "{fault:?}: {v}");
        let (state, how, fallback) = doctor_row(&v, "git");
        assert_eq!(state, "no", "{fault:?}: {how}");
        assert!(fallback.contains(fix), "{fault:?}: {how} -> {fallback}");
        let (state, how, _) = doctor_row(&v, "index");
        assert!(
            state == "partial" && how.starts_with(&index) && how.contains("git unreadable"),
            "{fault:?}: {state} {how}, was {index}"
        );
    }

    let v = r.ok(&sync, "");
    assert!(
        v["files"] == 1 && v["removed"] == 1 && v["warning"].is_null(),
        "{v}"
    );
}

/// int-t08761#ac10: doctor's `git` row names what slows or stops git here.
#[test]
fn doctor_says_what_git_runs_with() {
    let r = Repo::new("gitrow", "");
    let doctor = ["doctor", "--json"];
    let (state, how, _) = doctor_row(&r.ok(&doctor, ""), "git");
    assert_eq!(state, "yes", "{how}");
    assert!(how.starts_with("git ") && how.contains(" GB free"), "{how}");
    assert!(!how.contains("core.") && !how.contains("shallow"), "{how}");

    // A clone with one commit of two, a file monitor and its own hooks.
    r.put("src/a.txt", "more\n");
    r.commit("more");
    let from = format!("file://{}", r.root().display());
    std::fs::rename(r.root(), r.dir.join("full")).unwrap();
    let from = from.replace("/repo", "/full");
    let o = Command::new("git")
        .args(["clone", "-q", "--depth", "1", &from, "repo"])
        .current_dir(&r.dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    r.git(&["config", "core.fsmonitor", "/usr/bin/true"]);
    r.git(&["config", "core.hooksPath", ".husky"]);
    let (state, how, fallback) = doctor_row(&r.ok(&doctor, ""), "git");
    assert_eq!(state, "partial", "{how}");
    for part in [
        "shallow clone",
        "core.fsmonitor /usr/bin/true",
        "core.hooksPath .husky",
    ] {
        assert!(how.contains(part), "{part}: {how}");
    }
    assert!(fallback.contains("git fetch --unshallow"), "{fallback}");
}

/// int-t08761#ac12: a git that hangs costs an MCP server one call, whose
/// error names it: the next one is answered.
#[test]
fn an_mcp_server_outlives_a_git_that_hangs() {
    use std::io::Write;
    let r = Repo::scene("mcp", Planned);
    let call = |id: u32, name: &str, args: Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": name, "arguments": args}})
    };
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "t", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        call(2, "status", json!({})),
        call(3, "recall", json!({"ids": ["int-aaaaaa"]})),
    ];
    let t0 = Instant::now();
    let mut child = r.cmd(&["mcp"], Some(Hook)).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for l in &lines {
        writeln!(stdin, "{l}").unwrap();
    }
    drop(stdin);
    let o = child.wait_with_output().unwrap();
    assert!(t0.elapsed() < LIMIT, "{:?}", t0.elapsed());
    let text = String::from_utf8_lossy(&o.stdout);
    let reply = |id: u32| -> Value {
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["id"] == id)
            .unwrap_or_else(|| panic!("no reply to {id}: {text}"))
    };
    let hung = reply(2).to_string();
    assert!(hung.contains(HANGS), "{hung}");
    let next = reply(3);
    assert_ne!(next["result"]["isError"], true, "{next}");
    assert!(next.to_string().contains("Change a"), "{next}");
    assert!(r.still_hung().is_empty(), "the hook is gone");
}

/// int-t08761#ac12: git is waited for, not what its hook left running with
/// git's stderr open: that is no hang.
#[test]
fn a_process_a_hook_leaves_behind_is_not_waited_for() {
    let r = Repo::scene("helper", Free);
    let pid = r.dir.join("helper.pid");
    let hook = format!(
        "#!/bin/sh\nif [ ! -e '{0}' ]; then sleep 300 >/dev/null & echo $! >'{0}'; fi\nprintf 'token\\0/\\0'\n",
        pid.display()
    );
    std::fs::write(r.dir.join("shim/hook"), hook).unwrap();
    let mut c = r.cmd(&["verify", "tidy a", "--json"], Some(Hook));
    // Wide of any slow run, and well under the helper's 300 s.
    let o = c.env("KTESIO_GIT_TIMEOUT_S", "30").output().unwrap();
    let helper = std::fs::read_to_string(&pid).expect("the hook ran");
    let k = Command::new("kill").arg(helper.trim()).status().unwrap();
    assert_eq!(
        reply(&o)["pass"],
        true,
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(k.success(), "the helper is git's, and was left alone");
}

/// int-t08761#ac12: what ends ktb's process group, as a host does on a
/// cancel, ends a git that hangs and its hook too.
#[test]
fn a_cancelled_ktb_leaves_no_git_behind() {
    use std::os::unix::process::CommandExt;
    let r = Repo::scene("cancel", Free);
    let mut c = r.cmd(&["verify", "tidy a", "--json"], Some(Hook));
    c.env("KTESIO_GIT_TIMEOUT_S", "120").process_group(0);
    let mut child = c.spawn().unwrap();
    let t0 = Instant::now();
    while r.hung().len() < 2 {
        assert!(t0.elapsed() < LIMIT, "the hook never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    let group = format!("-{}", child.id());
    let k = Command::new("kill")
        .args(["-TERM", "--", &group])
        .status()
        .unwrap();
    child.wait().unwrap();
    let left = r.still_hung();
    for pid in &left {
        let _ = Command::new("kill").args(["-KILL", pid]).status();
    }
    assert!(k.success() && left.is_empty(), "still running: {left:?}");
}

/// int-t08761#ac17: a cache this machine has not vetted stays where it is
/// while git can't say whether it is tracked: the plan in it is still there
/// once git answers.
#[test]
fn an_unvetted_cache_waits_for_git() {
    let r = Repo::scene("unvetted", Unvetted);
    let aside = r.root().join(".ktesio/cache/index.db.unvetted");
    for fault in [Hook, Owner, Missing, Xcrun] {
        let o = r.run(&["recall", "--text", "a", "--json"], "", Some(fault));
        assert_eq!(o.status.code(), Some(3), "{fault:?}: {o:?}");
        assert!(!aside.exists(), "{fault:?}: moved aside");
    }
    let v = r.ok(&["verify", &r.task, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
}

/// [`Repo::scene`] `Moves` with `statuses`, made a sparse blobless clone
/// whose remote (`gone`, `origin` before) is out of reach.
fn offline(name: &str, statuses: &str) -> Repo {
    let r = Repo::scene(name, Moves);
    let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    r.put("ktesio.toml", &cfg.replace(MOVES, statuses));
    r.put("out/far.txt", "#ac int-aaaaaa#ac1\n");
    r.commit("far");
    r.git(&["config", "uploadpack.allowFilter", "true"]);
    std::fs::rename(r.root(), r.dir.join("origin")).unwrap();
    let run = |at: &Path, args: &[&str]| {
        let o = Command::new("git")
            .args(args)
            .current_dir(at)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", r.dir.join("no-config"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
    };
    let from = format!("file://{}", r.dir.join("origin").display());
    run(
        &r.dir,
        &[
            "clone",
            "-q",
            "--filter=blob:none",
            "--sparse",
            &from,
            "repo",
        ],
    );
    let root = r.root();
    run(&root, &["sparse-checkout", "set", "src", ".ktesio"]);
    run(&root, &["config", "user.email", "t@example.com"]);
    run(&root, &["config", "user.name", "T"]);
    r.ok(&["sync", "--json"], "");
    std::fs::rename(r.dir.join("origin"), r.dir.join("gone")).unwrap();
    r
}

/// int-t08761#ac18: a commit's status moves rest on every blob of HEAD. In a
/// sparse clone without them and no way to its remote, the commit is made
/// and the reply says no move was; `sync` still updates the index.
#[test]
fn a_partial_clone_offline_commits_and_syncs() {
    let r = offline("partial", MOVES);
    r.put("src/a.txt", "offline\n");
    let msg = "by ktb\n\nKtesio-Intent: int-aaaaaa";
    let v = r.ok(
        &[
            "verify",
            "change a",
            "--commit",
            "--tracked",
            "--message",
            msg,
            "--json",
        ],
        "",
    );
    assert_eq!(v["sha"], r.git(&["rev-parse", "HEAD"]), "{v}");
    let flags = v["flags"].to_string();
    assert!(flags.contains("no status move was made"), "{v}");
    assert!(r.git(&["status", "--porcelain"]).is_empty(), "{v}");

    r.put("src/new.rs", "pub fn fresh() {}\n");
    let v = r.ok(&["sync", "--json"], "");
    assert_eq!(v["files"], 1, "{v}");
    let said = v["warning"].as_str().unwrap_or_default();
    assert!(said.contains("status moves"), "{v}");

    // Online again, the next sync makes the move.
    std::fs::rename(r.dir.join("gone"), r.dir.join("origin")).unwrap();
    let v = r.ok(&["sync", "--json"], "");
    assert_eq!(v["moved"][0]["from_id"], "int-aaaaaa", "{v}");
    assert!(v["warning"].is_null(), "{v}");
}

/// int-t08761#ac18: a slice that closes offline makes its move only when no
/// event the status lists before it may have happened unread; the reply and
/// the moves then say the same, and the next `sync` makes the other one.
#[test]
fn a_slice_closed_offline_moves_as_its_status_lists() {
    let last = "[[status]]\nname = \"doing\"\nactive = true\n[[status]]\nname = \"shut\"\n\
        [[status]]\nname = \"done\"\ndone = true\n";
    for (name, on, moves) in [
        (
            "shut-after",
            "committed = \"doing\", slice-closed = \"shut\"",
            false,
        ),
        (
            "shut-first",
            "slice-closed = \"shut\", committed = \"doing\"",
            true,
        ),
    ] {
        let r = offline(
            name,
            &format!("\n[[status]]\nname = \"todo\"\non = {{ {on} }}\n{last}"),
        );
        let p = r.ok(
            &["plan", "--json"],
            &json!({"intent": "int-aaaaaa", "tasks": [{"goal": "Change a", "files": ["src/a.txt"]}]})
                .to_string(),
        );
        r.put("src/a.txt", "offline\n");
        let t = p["tasks"][0]["id"].as_str().unwrap();
        let v = r.ok(&["verify", t, "--commit", "--json"], "");
        assert_eq!(v["sha"], r.git(&["rev-parse", "HEAD"]), "{v}");
        let flags = v["flags"].to_string();
        if moves {
            assert_eq!(v["moved"][0]["to"], "shut", "{v}");
            assert!(flags.contains("no other status move was made"), "{v}");
            continue;
        }
        assert!(v["moved"].is_null(), "{v}");
        assert!(
            flags.contains("no status move was made")
                && flags.contains("int-aaaaaa (todo -> shut on slice-closed)"),
            "{v}"
        );
        std::fs::rename(r.dir.join("gone"), r.dir.join("origin")).unwrap();
        let v = r.ok(&["sync", "--json"], "");
        assert_eq!(v["moved"][0]["to"], "doing", "{v}");
    }
}

/// int-t08761#ac19: what the moves step did is said when the listing after
/// it fails: a refusal joins its warning, a hang names the moves in the
/// tree.
#[test]
fn a_sync_names_its_moves_when_the_listing_fails() {
    let r = Repo::scene("listing", Moves);
    r.commit("work");
    r.ok(&["sync", "--json"], "");
    r.git(&[
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "by hand\n\nKtesio-Intent: int-aaaaaa",
    ]);
    let o = r.run(&["sync", "--json"], "", Some(HangOn(" ls-files -z -co ")));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(
        err.contains("no answer in 2 s") && err.contains("int-aaaaaa (todo -> doing)"),
        "{err}"
    );

    // A mark that can't be saved, and a listing git refuses.
    let mark = r.root().join(".ktesio/cache/moved");
    std::fs::remove_file(&mark).unwrap();
    std::fs::create_dir(&mark).unwrap();
    let v = reply(&r.run(&["sync", "--json"], "", Some(FailOn(" ls-files -z -co "))));
    let said = v["warning"].as_str().unwrap_or_default();
    assert!(
        said.contains("git did not list the files") && said.contains("moves mark not saved"),
        "{v}"
    );
}

/// int-t08761#ac14: a git that can't say what is unfinished ends a run as
/// an unfinished operation does: no agent starts, nothing is called a
/// failed verify, and the slice waits, open.
#[test]
fn a_run_git_refuses_leaves_the_slice_open() {
    let r = Repo::scene("run", Planned);
    let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    let started = r.dir.join("started");
    r.put(
        "ktesio.toml",
        &format!(
            "{cfg}\n[run]\ncmd = \"cat >/dev/null; echo x >>'{}'\"\n",
            started.display()
        ),
    );
    let o = r.run(&["run", "--json"], "", Some(Owner));
    let v = reply(&o);
    assert!(!started.exists(), "{v}");
    let said = v["stopped"].as_str().unwrap_or_default();
    assert!(
        said.contains(SAFE) && !said.contains("verify failed"),
        "{v}"
    );
    assert_eq!(v["tasks"][0]["status"], "paused", "{v}");
    let o = r.run(&["run", "--json"], "", None);
    assert!(started.exists(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// int-t08761#ac16: another worktree of this repo, kept in an ignored or
/// untracked folder of it, is no part of the tree under test: a pass is
/// still cached. A repo of its own in there still turns the cache off.
#[test]
fn a_linked_worktree_inside_keeps_the_cache() {
    let r = Repo::new("inside", "");
    r.git(&["worktree", "add", "-q", "-b", "x", ".claude/worktrees/x"]);
    let verify = ["verify", "tidy a", "--json"];
    r.put("src/a.txt", "edited\n");
    assert!(!cached(&r.ok(&verify, "")));
    assert!(cached(&r.ok(&verify, "")), "a linked worktree");
    // A copy of one's `.git` file makes no worktree of the folder it is in.
    let link = r.root().join(".claude/worktrees/x/.git");
    r.put("src/fake/.git", &std::fs::read_to_string(link).unwrap());
    r.put("src/fake/f", "x\n");
    r.ok(&verify, "");
    assert!(!cached(&r.ok(&verify, "")), "a copied .git file");
    std::fs::remove_dir_all(r.root().join("src/fake")).unwrap();
    assert!(cached(&r.ok(&verify, "")));
    r.git(&["init", "-q", "nest"]);
    r.put("nest/f", "x\n");
    r.ok(&verify, "");
    assert!(!cached(&r.ok(&verify, "")), "a nested repo");
}
