//! int-15zrzw#ac1, int-15zrzw#ac2, int-15zrzw#ac3
//!
//! What verify's commit holds, as one table: every kind of change (tracked,
//! new, deleted, renamed, partly staged, a record, ...) at a path of each
//! owner (the task, a sibling beside it, a finished one, a later one, nobody)
//! under each kind of verify (planned, a follow-up, no `files`, free text, a
//! merge) and each flag. [`fate`] says what the rules make of a cell and
//! [`Run::check`] states the invariants once, from what git shows:
//!
//! - the commit holds exactly the paths the rules allow, each as the tree
//!   had it when the checks ran, however much of it was staged;
//! - every other change is named in `left_out`;
//! - the index keeps all else, what others staged included;
//! - a verify with no `--commit`, or one held, refused or failed, leaves HEAD
//!   and the index as they were, and none ever touches the tree.
//!
//! A new way to lose or add a path to a commit is a row in [`CHANGES`], or a
//! line in one of the tests, not a test file of its own. Each scope bug
//! fixed so far is one:
//!
//! | fix | caught by |
//! |---|---|
//! | #38 | `old`, left out of a task with no `files`; `new`, refused in free text |
//! | #62 | `new` and the records, for nobody, left out of a planned commit |
//! | #251 | every tracked, unstaged change of another path holds the commit |
//! | #248 | `droppings/node_modules`, left out of every commit and named |
//! | #277 | staged changes beside the task; [`meanwhile`] |
//! | #291 | `named`, new for nobody and imported by the task's code |
//! | #328 | a commit refused after a sibling staged, in [`a_planned_task`] |

#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// Who a changed path belongs to; its folder under `src/`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    /// The verified task.
    Own,
    /// A task in its parallel group, not done.
    Beside,
    /// A finished task of the slice.
    Done,
    /// A task of a later group.
    Later,
    Nobody,
}
use Owner::*;
const OWNERS: [Owner; 5] = [Own, Beside, Done, Later, Nobody];

impl Owner {
    fn dir(self) -> String {
        format!("src/{self:?}").to_lowercase()
    }
}

/// What is verified.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    Planned,
    /// A done task with more changes.
    FollowUp,
    /// A planned task that names no `files`.
    Whole,
    Free,
    Merge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Flag {
    /// No `--commit`.
    None,
    Commit,
    /// `--commit --tracked`.
    Tracked,
}
const FLAGS: [Flag; 3] = [Flag::None, Flag::Commit, Flag::Tracked];

/// How git sees a changed path.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    /// Tracked, its change not staged.
    Tracked,
    /// Staged, wholly or in part.
    Staged,
    Untracked,
    /// Untracked, and code of the task imports it.
    Named,
    /// Untracked since before the slice was planned.
    Old,
    /// A tool's dropping git doesn't ignore.
    Junk,
    /// A record the slice wrote, or not.
    Record(bool),
}

/// What becomes of a change in a `--commit`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    In,
    /// Left out, and named.
    Out,
    /// Named, and the commit waits for someone to say whose it is.
    Held,
}

/// The rules (docs: "What a commit holds").
fn fate(task: Task, flag: Flag, owner: Owner, class: Class) -> Fate {
    let untracked = matches!(class, Class::Untracked | Class::Named | Class::Old);
    match (task, class) {
        (_, Class::Junk) => Fate::Out,
        (Task::Planned | Task::FollowUp, Class::Record(mine)) => {
            if mine {
                Fate::In
            } else {
                Fate::Out
            }
        }
        // A merge and `--tracked` leave every untracked file alone.
        _ if untracked && (flag == Flag::Tracked || task == Task::Merge) => Fate::Out,
        (Task::Planned | Task::FollowUp, _) => {
            // A follow-up covers the finished tasks' files too, but for what
            // was lying there before the slice.
            if owner == Own || (task == Task::FollowUp && owner == Done && class != Class::Old) {
                return Fate::In;
            }
            match class {
                // Its own verify takes it.
                _ if owner == Beside => Fate::Out,
                // Staging says a file belongs.
                Class::Staged => Fate::In,
                Class::Tracked | Class::Named => Fate::Held,
                _ => Fate::Out,
            }
        }
        (Task::Whole, Class::Old) => Fate::Out,
        _ => Fate::In,
    }
}

/// A path a change touched.
struct Touched {
    path: String,
    class: Class,
    /// Git's rename names only the new path; this is the old one, which
    /// goes where that goes.
    from: Option<String>,
}

fn at(path: String, class: Class) -> Touched {
    Touched {
        path,
        class,
        from: None,
    }
}

/// The changes of one tree being made. What git is to do waits for
/// [`Making::end`], so that a tree of them all takes three git calls.
struct Making<'a> {
    r: &'a Repo,
    /// To stage, as the tree has it then.
    add: Vec<String>,
    /// To `git add -N`: tracked, with nothing staged.
    note: Vec<String>,
    /// To `git rm --cached`.
    untrack: Vec<String>,
    /// What a path holds once the rest is staged.
    then: Vec<(String, String)>,
}

impl Making<'_> {
    /// Rename `<name>-old.txt` to `<name>.txt`.
    fn mv(&self, d: &str, name: &str) -> (String, String) {
        let (old, new) = (format!("{d}/{name}-old.txt"), format!("{d}/{name}.txt"));
        let root = self.r.root();
        std::fs::rename(root.join(&old), root.join(&new)).unwrap();
        (old, new)
    }
    fn end(self) {
        let spec = |ps: &[String]| ps.join("\0");
        for (args, ps) in [
            (&["add", "-A"][..], &self.add),
            (&["add", "-N"], &self.note),
            (&["rm", "-q", "--cached"], &self.untrack),
        ] {
            if !ps.is_empty() {
                let mut args = args.to_vec();
                args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
                self.r.git_with(&args, &spec(ps));
            }
        }
        for (p, text) in &self.then {
            self.r.put(p, text);
        }
    }
}

type Make = fn(&mut Making, &str) -> Vec<Touched>;

/// Each change made at a path of its own under an owner's folder. `old` and
/// the `*-old` files are there before: see [`Repo::base`].
const CHANGES: &[(&str, Make)] = &[
    ("edit", |m, d| {
        let p = format!("{d}/edit.txt");
        m.r.put(&p, "edited\n");
        vec![at(p, Class::Tracked)]
    }),
    ("edit-staged", |m, d| {
        let p = format!("{d}/edit-staged.txt");
        m.r.put(&p, "edited\n");
        m.add.push(p.clone());
        vec![at(p, Class::Staged)]
    }),
    // One hunk staged, the next one not: the checks ran on both.
    ("partial", |m, d| {
        let p = format!("{d}/partial.txt");
        let was = m.r.read(&p);
        m.r.put(&p, &format!("staged\n{was}"));
        m.add.push(p.clone());
        m.then
            .push((p.clone(), format!("staged\n{was}not staged\n")));
        vec![at(p, Class::Staged)]
    }),
    ("mode", |m, d| {
        let p = format!("{d}/mode.txt");
        let f = m.r.root().join(&p);
        // Not run: only its mode matters.
        std::fs::set_permissions(f, PermissionsExt::from_mode(0o755)).unwrap();
        vec![at(p, Class::Tracked)]
    }),
    ("link", |m, d| {
        let p = format!("{d}/link.txt");
        m.r.rm(&p);
        symlink("edit.txt", m.r.root().join(&p)).unwrap();
        vec![at(p, Class::Tracked)]
    }),
    ("new", |m, d| {
        let p = format!("{d}/new.txt");
        m.r.put(&p, &lines(&p));
        vec![at(p, Class::Untracked)]
    }),
    ("new-staged", |m, d| {
        let p = format!("{d}/new-staged.txt");
        m.r.put(&p, &lines(&p));
        m.add.push(p.clone());
        vec![at(p, Class::Staged)]
    }),
    ("new-partial", |m, d| {
        let p = format!("{d}/new-partial.txt");
        m.r.put(&p, &lines(&p));
        m.add.push(p.clone());
        m.then.push((p.clone(), lines(&p) + "not staged\n"));
        vec![at(p, Class::Staged)]
    }),
    ("new-noted", |m, d| {
        let p = format!("{d}/new-noted.txt");
        m.r.put(&p, &lines(&p));
        m.note.push(p.clone());
        vec![at(p, Class::Tracked)]
    }),
    ("named", |m, d| {
        let word = format!("named-{}", d.rsplit('/').next().unwrap());
        let p = format!("{d}/{word}.ts");
        m.r.put(&p, &lines(&p));
        let code = m.r.read(WORK);
        m.r.put(WORK, &format!("{code}import x from '../{word}'\n"));
        vec![at(p, Class::Named)]
    }),
    ("old", |_, d| vec![at(format!("{d}/old.txt"), Class::Old)]),
    ("delete", |m, d| {
        let p = format!("{d}/delete.txt");
        m.r.rm(&p);
        vec![at(p, Class::Tracked)]
    }),
    ("delete-staged", |m, d| {
        let p = format!("{d}/delete-staged.txt");
        m.r.rm(&p);
        m.add.push(p.clone());
        vec![at(p, Class::Staged)]
    }),
    // int-15zrzw#ac6: no longer tracked, kept in the tree and ignored.
    ("untrack", |m, d| {
        let p = format!("{d}/untrack.txt");
        m.untrack.push(p.clone());
        vec![at(p, Class::Staged)]
    }),
    ("move", |m, d| {
        let (old, new) = m.mv(d, "move");
        vec![at(old, Class::Tracked), at(new, Class::Untracked)]
    }),
    // int-15zrzw#ac5: git pairs these two, though neither change is staged.
    ("move-noted", |m, d| {
        let (old, new) = m.mv(d, "move-noted");
        m.note.push(new.clone());
        vec![at(old, Class::Tracked), at(new, Class::Tracked)]
    }),
    ("move-staged", |m, d| {
        let (old, new) = m.mv(d, "move-staged");
        m.add.extend([old.clone(), new.clone()]);
        vec![Touched {
            path: new,
            class: Class::Staged,
            from: Some(old),
        }]
    }),
    ("move-partial", |m, d| {
        let (old, new) = m.mv(d, "move-partial");
        m.add.extend([old.clone(), new.clone()]);
        m.then.push((new.clone(), m.r.read(&new) + "not staged\n"));
        vec![Touched {
            path: new,
            class: Class::Staged,
            from: Some(old),
        }]
    }),
    // A link: a `node_modules/` rule would not ignore it.
    ("droppings", |m, d| {
        let p = format!("{d}/droppings/node_modules");
        std::fs::create_dir_all(m.r.root().join(&p).parent().unwrap()).unwrap();
        symlink("/nonexistent", m.r.root().join(&p)).unwrap();
        vec![at(p, Class::Junk)]
    }),
    ("record", |m, d| {
        let mine = d == Own.dir();
        // Ids have no `o`, `l`, `i` or `u`.
        let n = OWNERS.iter().position(|o| o.dir() == d).unwrap();
        let id = format!("dec-{n:0>6}");
        let p = format!(".ktesio/decisions/{id}.md");
        let links = if mine {
            "links = [\"implements:int-aaaaaa\"]\n"
        } else {
            ""
        };
        m.r.put(
            &p,
            &format!(
                "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"About {d}\"\ncreated = \"2026-01-01\"\n{links}+++\n\nWhy.\n"
            ),
        );
        vec![at(p, Class::Record(mine))]
    }),
];

const KTB: &str = env!("CARGO_BIN_EXE_ktb");

/// The file every cell edits, so that the task has work to commit.
const WORK: &str = "src/own/work.ts";

/// Lines no other path has, so git never pairs two of them as a rename.
fn lines(path: &str) -> String {
    (0..8).map(|i| format!("{path} {i}\n")).collect()
}

struct Repo {
    dir: PathBuf,
    /// The verified task, when it is a planned one.
    id: String,
    task: Task,
}

impl Repo {
    /// A repo with a task of kind `task` ready to verify. Its check is
    /// `check.sh` beside the repo, which a cell may rewrite.
    fn base(task: Task) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-matrix-{task:?}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let mut r = Repo {
            dir,
            id: String::new(),
            task,
        };
        r.git(&["init", "-q", "--template="]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        // It runs on after the commit, and would race the copies.
        r.git(&["config", "maintenance.auto", "false"]);
        r.checks("true");
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"sh ../check.sh\"]\n",
        );
        r.put(".gitignore", "untrack.txt\n");
        r.put(".ktesio/.gitignore", "cache/\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Change it all\"\ncreated = \"2026-01-01\"\n+++\n\nWhy.\n",
        );
        r.put(WORK, &lines(WORK));
        for o in OWNERS {
            for f in [
                "edit",
                "edit-staged",
                "partial",
                "mode",
                "link",
                "delete",
                "delete-staged",
                "untrack",
                "move-old",
                "move-noted-old",
                "move-staged-old",
                "move-partial-old",
            ] {
                let p = format!("{}/{f}.txt", o.dir());
                r.put(&p, &lines(&p));
            }
        }
        r.git(&["add", "-A"]);
        r.git(&["add", "-f", "src"]);
        r.git(&["commit", "-qm", "start"]);
        match task {
            Task::Free => {}
            Task::Merge => {
                r.git(&["checkout", "-qb", "side"]);
                r.put("src/side.txt", "side\n");
                r.git(&["add", "-A"]);
                r.git(&["commit", "-qm", "side"]);
                r.git(&["checkout", "-q", "-"]);
                r.git(&["commit", "-q", "--allow-empty", "-m", "main"]);
                r.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
            }
            _ => {
                for o in OWNERS {
                    let p = format!("{}/old.txt", o.dir());
                    r.put(&p, &lines(&p));
                }
                let own = if task == Task::Whole {
                    json!([])
                } else {
                    json!(["src/own/"])
                };
                let p = r.ok(
                    &["plan", "--json"],
                    &json!({"intent": "int-aaaaaa", "tasks": [
                        {"goal": "First", "files": ["src/done/"]},
                        {"goal": "Change own", "files": own, "depends": [0]},
                        {"goal": "Change beside", "files": ["src/beside/"], "depends": [0]},
                        {"goal": "Change later", "files": ["src/later/"], "depends": [1]}
                    ]})
                    .to_string(),
                );
                let id = |i: usize| p["tasks"][i]["id"].as_str().unwrap().to_string();
                r.put("src/done/first.txt", "first\n");
                r.ok(&["verify", &id(0), "--commit", "--json"], "");
                r.id = id(1);
                if task == Task::FollowUp {
                    r.put("src/own/first.txt", "first\n");
                    r.ok(&["verify", &id(1), "--commit", "--json"], "");
                }
                // The finished tasks took the old files in their folders.
                for o in [Done, Own] {
                    let p = format!("{}/old.txt", o.dir());
                    if !r.git(&["ls-files", &p]).is_empty() {
                        r.git(&["rm", "-q", "--cached", &p]);
                        r.git(&["commit", "-qm", "leave the old file alone"]);
                    }
                }
            }
        }
        r
    }
    /// A copy to run one cell in.
    fn copy(&self, n: &str) -> Repo {
        let dir = PathBuf::from(format!("{}-{n}", self.dir.display()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = Repo {
            dir,
            id: self.id.clone(),
            task: self.task,
        };
        copy_dir(&self.dir, &r.dir);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn checks(&self, script: &str) {
        std::fs::write(self.dir.join("check.sh"), script).unwrap();
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn rm(&self, rel: &str) {
        std::fs::remove_file(self.root().join(rel)).unwrap();
    }
    fn git(&self, args: &[&str]) -> String {
        self.git_with(args, "")
    }
    fn git_with(&self, args: &[&str], stdin: &str) -> String {
        let o = self.run("git", args, stdin);
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "git {args:?}: {err}");
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, bin: &str, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("KTESIO_HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut to = child.stdin.take().unwrap();
        to.write_all(stdin.as_bytes()).unwrap();
        drop(to);
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(KTB, args, stdin);
        let err = String::from_utf8_lossy(&o.stderr);
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(o.status.success(), "{args:?}: {err}{out}");
        serde_json::from_str(&out).unwrap()
    }
    /// Verify the repo's task: the reply, or what the error said.
    fn verify(&self, flag: Flag) -> Result<Value, String> {
        let what = match self.task {
            Task::Free => "change it",
            Task::Merge => "merge",
            _ => &self.id,
        };
        let mut args = vec!["verify", what, "--json"];
        match flag {
            Flag::None => {}
            Flag::Commit => args.push("--commit"),
            Flag::Tracked => args.extend(["--commit", "--tracked"]),
        }
        let o = self.run(KTB, &args, "");
        serde_json::from_slice(&o.stdout)
            .map_err(|_| String::from_utf8_lossy(&o.stderr).into_owned())
    }
    /// The paths HEAD's commit changed.
    fn committed(&self) -> BTreeSet<String> {
        self.git(&["diff", "--name-only", "--no-renames", "HEAD^1", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect()
    }
    /// A commit hook that does `first`, then refuses the commit.
    fn refuse_commits(&self, first: &str) {
        let d = self.root().join(".git/hooks");
        std::fs::create_dir_all(&d).unwrap();
        exe::write_exe(
            d.join("pre-commit"),
            format!("#!/bin/sh\n{first}\necho refused >&2\nexit 1\n"),
        );
    }
    fn state(&self) -> State {
        let mut tree = BTreeMap::new();
        read_tree(&self.root(), &self.root(), &mut tree);
        let by_path = |text: String, at: fn(&str) -> (&str, &str)| {
            text.split('\0')
                .filter(|l| !l.is_empty())
                .map(|l| {
                    let (what, path) = at(l);
                    (path.to_string(), what.to_string())
                })
                .collect()
        };
        State {
            head: self.git(&["rev-parse", "HEAD"]).trim().to_string(),
            // Refreshes the index, so it goes first.
            status: by_path(
                self.git(&["status", "--porcelain", "-z", "--no-renames", "-uall"]),
                |l| (&l[..2], &l[3..]),
            ),
            index: by_path(self.git(&["ls-files", "-s", "-z"]), |l| {
                l.split_once('\t').unwrap()
            }),
            tree,
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy_dir(&p, &q);
        } else {
            // Not run: the repos copied hold no program.
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

/// Every file under `dir` with its mode and bytes (a link's target), but
/// for git's own and the cache.
fn read_tree(root: &Path, dir: &Path, out: &mut BTreeMap<String, (u32, Vec<u8>)>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap().to_str().unwrap().to_string();
        let meta = std::fs::symlink_metadata(&p).unwrap();
        if rel == ".git" || rel == ".ktesio/cache" {
            continue;
        } else if meta.is_dir() {
            read_tree(root, &p, out);
        } else {
            let bytes = if meta.is_symlink() {
                let to = std::fs::read_link(&p).unwrap();
                to.to_str().unwrap().as_bytes().to_vec()
            } else {
                std::fs::read(&p).unwrap()
            };
            out.insert(rel, (meta.permissions().mode(), bytes));
        }
    }
}

/// What a verify may change, read from git and the disk.
#[derive(Clone, PartialEq)]
struct State {
    head: String,
    /// `XY` of each path that differs; an `add -N` mark shows here.
    status: BTreeMap<String, String>,
    /// Mode, blob and stage of each path in the index.
    index: BTreeMap<String, String>,
    tree: BTreeMap<String, (u32, Vec<u8>)>,
}

impl State {
    #[track_caller]
    fn unchanged(&self, after: &State, what: &str) {
        assert_eq!(self.head, after.head, "{what}: HEAD moved");
        assert_eq!(self.status, after.status, "{what}: git status changed");
        assert_eq!(self.index, after.index, "{what}: the index changed");
        assert!(self.tree == after.tree, "{what}: the tree changed");
    }
}

/// One verify over some changes, made in a copy of `base`.
struct Run {
    r: Repo,
    flag: Flag,
    what: String,
    before: State,
    /// Each changed path but a rename's old name, with its fate.
    fates: BTreeMap<String, Fate>,
    /// The old name of each staged rename, with the new one's fate.
    sources: BTreeMap<String, Fate>,
}

type Cell = (Owner, &'static str, Make);

impl Run {
    fn new(base: &Repo, flag: Flag, name: &str, cells: &[Cell]) -> Run {
        let r = base.copy(&format!("{flag:?}-{name}"));
        r.put(WORK, "changed\n");
        let mut fates = BTreeMap::from([(WORK.to_string(), Fate::In)]);
        let mut sources = BTreeMap::new();
        if r.task == Task::Merge {
            fates.insert("src/side.txt".into(), Fate::In);
        }
        let mut m = Making {
            r: &r,
            add: Vec::new(),
            note: Vec::new(),
            untrack: Vec::new(),
            then: Vec::new(),
        };
        for (owner, _, make) in cells {
            for t in make(&mut m, &owner.dir()) {
                let f = fate(r.task, flag, *owner, t.class);
                sources.extend(t.from.map(|p| (p, f)));
                fates.insert(t.path, f);
            }
        }
        m.end();
        // Always in the tree of a plan's repo, whichever cells are asked.
        if !matches!(r.task, Task::Free | Task::Merge) {
            for o in OWNERS {
                let f = fate(r.task, flag, o, Class::Old);
                fates.insert(format!("{}/old.txt", o.dir()), f);
            }
        }
        Run {
            flag,
            what: format!("{:?} {flag:?} {name}", r.task),
            before: r.state(),
            fates,
            sources,
            r,
        }
    }
    fn with(&self, f: Fate) -> BTreeSet<String> {
        let of = self.fates.iter().filter(|(_, g)| **g == f);
        of.map(|(p, _)| p.clone()).collect()
    }
    /// The invariants, over one verify.
    fn check(self) {
        let what = &self.what;
        let v = self.r.verify(self.flag);
        let v = v.unwrap_or_else(|e| panic!("{what}: {e}"));
        let after = self.r.state();
        let mut left: BTreeSet<String> = v["left_out"]
            .as_array()
            .map(|a| a.iter().map(|p| p.as_str().unwrap().into()).collect())
            .unwrap_or_default();
        // A rename left out goes by its new name; its old one may be named.
        left.retain(|p| self.sources.get(p) != Some(&Fate::Out));
        let (taken, mut named, held) = (
            self.with(Fate::In),
            self.with(Fate::Out),
            self.with(Fate::Held),
        );
        named.extend(held.iter().cloned());
        assert_eq!(left, named, "{what}: left_out\n{v}");

        if self.flag == Flag::None {
            assert_eq!(v["pass"], true, "{what}: {v}");
            self.before.unchanged(&after, what);
            return;
        }
        if !held.is_empty() {
            assert_eq!((&v["pass"], &v["next"]), (&json!(false), &json!("pause")));
            let why = v["failure"].as_str().unwrap();
            let why = why.split_once("`git add`").unwrap().0;
            // It names eight and counts the rest.
            let count = format!("leave out {} change(s)", held.len());
            assert!(why.contains(&count), "{what}: {held:?}\n{why}");
            let names = why.rsplit(": ").next().unwrap().split(" (+").next();
            for p in names.unwrap().trim_end_matches(". ").split(", ") {
                assert!(held.contains(p), "{what}: {p} holds nothing\n{why}");
            }
            self.before.unchanged(&after, what);
            return;
        }
        assert_eq!((&v["pass"], &v["next"]), (&json!(true), &json!("done")));
        assert_eq!(v["sha"], after.head.as_str(), "{what}: {v}");
        let parent = self.r.git(&["rev-parse", "HEAD^1"]);
        assert_eq!(parent.trim(), self.before.head, "{what}: one commit");
        let commit = self.r.committed();
        let mut allowed = taken;
        let of = self.sources.iter().filter(|(_, f)| **f == Fate::In);
        allowed.extend(of.map(|(p, _)| p.clone()));
        assert_eq!(commit, allowed, "{what}: the commit's paths\n{v}");
        // The tree is as the checks saw it, and a path of the commit that
        // differs from HEAD would be in git's status: so each went in whole.
        assert!(self.before.tree == after.tree, "{what}: the tree changed");
        let mut rest = self.before.clone();
        rest.status.retain(|p, _| !allowed.contains(p));
        assert_eq!(rest.status, after.status, "{what}: git status");
        let others = |s: &State| -> Vec<(String, String)> {
            let of = s.index.iter().filter(|(p, _)| !allowed.contains(*p));
            of.map(|(p, e)| (p.clone(), e.clone())).collect()
        };
        assert_eq!(others(&self.before), others(&after), "{what}: the index");
    }
}

/// Whether some path of this change holds the commit.
fn holds(task: Task, flag: Flag, (owner, name, _): &Cell) -> bool {
    let class = match *name {
        "edit" | "mode" | "link" | "new-noted" | "delete" | "move" | "move-noted" => Class::Tracked,
        "named" => Class::Named,
        _ => return false,
    };
    fate(task, flag, *owner, class) == Fate::Held
}

/// What a commit can take with a sibling's changes staged: git can't split
/// off a path no longer tracked whose file is kept.
fn beside_others((owner, name, _): &Cell) -> bool {
    *owner == Beside || *name != "untrack"
}

fn cells(keep: impl Fn(Owner, &str) -> bool) -> Vec<Cell> {
    let mut v = Vec::new();
    for o in OWNERS {
        for (name, make) in CHANGES {
            if keep(o, name) {
                v.push((o, *name, *make));
            }
        }
    }
    v
}

/// Every cell of a plan's task. Changes that hold a commit are verified
/// apart, an owner at a time.
fn planned(base: &Repo) {
    let task = base.task;
    Run::new(base, Flag::None, "all", &cells(|_, _| true)).check();
    for flag in [Flag::Commit, Flag::Tracked] {
        let (held, free): (Vec<Cell>, Vec<Cell>) = cells(|_, _| true)
            .into_iter()
            .partition(|c| holds(task, flag, c));
        for o in OWNERS {
            let of: Vec<Cell> = held.iter().filter(|c| c.0 == o).copied().collect();
            if !of.is_empty() {
                Run::new(base, flag, &format!("holds-{o:?}"), &of).check();
            }
        }
        // With nothing of a sibling's staged the commit takes the index as
        // it is, else only the task's paths of it.
        let apart: Vec<Cell> = free.iter().filter(|c| c.0 != Beside).copied().collect();
        Run::new(base, flag, "apart", &apart).check();
        let all: Vec<Cell> = free.into_iter().filter(beside_others).collect();
        Run::new(base, flag, "all", &all).check();
    }
}

/// int-15zrzw#ac4: the checks and other sessions write while verify runs. A
/// file the checks made is nobody's: it stays untracked. One they removed is
/// gone. What another session staged is its own, left staged and named,
/// unless the task has no `files` to tell by: such a commit takes the index
/// as it is (dec-sra1ef).
fn meanwhile(base: &Repo, flag: Flag) {
    // New ones a commit takes: a record, and without `files` any other.
    let whole = base.task == Task::Whole;
    let given = cells(|o, n| o == Own && (n == "record" || (whole && n == "new")));
    let run = Run::new(base, flag, "meanwhile", &given);
    let what = &run.what;
    let gone: Vec<&str> = run
        .fates
        .keys()
        .map(String::as_str)
        .filter(|p| p.starts_with(".ktesio/") || p.ends_with("/new.txt"))
        .collect();
    assert_eq!(gone.len(), given.len(), "{what}");
    // A folder in the place of one: what is in it is the checks' too.
    let folder = if whole { "src/own/new.txt" } else { "" };
    run.r.checks(&format!(
        "for d in own beside nobody; do echo late > src/$d/late.txt; done
         git add src/*/late.txt
         echo made > src/nobody/made.txt
         rm {}
         for d in {folder}; do mkdir $d; echo made > $d/made.txt; done",
        gone.join(" ")
    ));
    let v = run.r.verify(flag).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(v["next"], "done", "{what}: {v}");
    let after = run.r.state();
    let commit = run.r.committed();
    let scoped = matches!(base.task, Task::Planned | Task::FollowUp);
    assert!(commit.contains("src/own/late.txt"), "{what}: {v}");
    for p in ["src/beside/late.txt", "src/nobody/late.txt"] {
        assert_eq!(commit.contains(p), !scoped, "{what}: {p}\n{v}");
        let left = v["left_out"].to_string().contains(p);
        assert_eq!(left, scoped, "{what}: {p}\n{v}");
        let staged = after.status.get(p).map(String::as_str);
        assert_eq!(staged, scoped.then_some("A "), "{what}: {p}");
    }
    let made = after.status.get("src/nobody/made.txt");
    assert_eq!(made.map(String::as_str), Some("??"), "{what}: {v}");
    for p in gone {
        let taken = commit.iter().any(|c| c.starts_with(p));
        assert!(!taken, "{what}: {p} was gone\n{commit:?}");
    }
}

/// int-15zrzw#ac4: a tracked file the checks rewrite (a lock file, a
/// snapshot) goes into a commit with no `files` to tell by, whatever the
/// change was when they started: here one change, `name`, and no other.
fn rewritten(base: &Repo, flag: Flag, name: &str) {
    let given = cells(|o, n| o == Own && n == name);
    let run = Run::new(base, flag, name, &given);
    run.r.git(&["checkout", "-q", "--", WORK]);
    let lock = "src/nobody/edit.txt";
    run.r.checks(&format!("echo lock > {lock}"));
    let v = run.r.verify(flag).unwrap();
    let want = BTreeSet::from([lock.to_string(), format!("src/own/{name}.txt")]);
    assert_eq!(run.r.committed(), want, "{}: {v}", run.what);
}

/// Everything that goes in or stays out, for a verify that then fails.
fn doomed(base: &Repo, flag: Flag, name: &str) -> Run {
    let planless = matches!(base.task, Task::Free | Task::Merge);
    let mut given = cells(|_, n| !(planless && n == "old"));
    given.retain(|c| !holds(base.task, flag, c) && beside_others(c));
    Run::new(base, flag, name, &given)
}

fn failing_check(base: &Repo) {
    let run = doomed(base, Flag::Commit, "check");
    run.r.checks("echo broken; exit 1");
    let v = run.r.verify(run.flag).unwrap();
    assert_eq!(v["pass"], false, "{}: {v}", run.what);
    run.before.unchanged(&run.r.state(), &run.what);
}

/// A hook that refuses the commit.
fn refused_commit(base: &Repo, flag: Flag) {
    let run = doomed(base, flag, "hook");
    run.r.refuse_commits("");
    let e = run.r.verify(flag).unwrap_err();
    assert!(e.contains("refused"), "{}: {e}", run.what);
    run.before.unchanged(&run.r.state(), &run.what);
}

/// A path git will not stage, once it has staged others: the checks have it
/// ignored.
fn refused_path(base: &Repo) {
    let run = doomed(base, Flag::Commit, "path");
    run.r
        .checks("mkdir -p .git/info; echo new.txt > .git/info/exclude");
    let e = run.r.verify(run.flag).unwrap_err();
    assert!(e.contains("ignored"), "{}: {e}", run.what);
    assert!(!e.contains("not restored"), "{}: {e}", run.what);
    run.r.rm(".git/info/exclude");
    run.before.unchanged(&run.r.state(), &run.what);
}

#[test]
fn a_planned_task() {
    let base = Repo::base(Task::Planned);
    planned(&base);
    meanwhile(&base, Flag::Commit);
    failing_check(&base);
    refused_path(&base);
    refused_commit(&base, Flag::Commit);

    // What a sibling stages once the commit has begun outlives its failure.
    let given = cells(|o, n| o == Own && n.ends_with("-staged"));
    let run = Run::new(&base, Flag::Commit, "late", &given);
    let late = "src/beside/late.txt";
    run.r.refuse_commits(&format!(
        "unset GIT_INDEX_FILE; echo late > {late}; git add {late}"
    ));
    run.r.verify(run.flag).unwrap_err();
    let (mut before, after) = (run.before.clone(), run.r.state());
    assert!(after.index.contains_key(late), "{late} was unstaged");
    before.status.insert(late.into(), "A ".into());
    before.tree.insert(late.into(), after.tree[late].clone());
    before.index.insert(late.into(), after.index[late].clone());
    before.unchanged(&after, &run.what);

    // See `beside_others`: it says so, and commits nothing.
    let given = cells(|o, n| n == if o == Own { "untrack" } else { "edit-staged" });
    let run = Run::new(&base, Flag::Commit, "untrack", &given);
    let e = run.r.verify(run.flag).unwrap_err();
    assert!(
        e.contains("src/own/untrack.txt is no longer tracked"),
        "{e}"
    );
    run.before.unchanged(&run.r.state(), &run.what);

    // int-15zrzw#ac6: a task file removed from the index with `--cached` but
    // still in the tree and not ignored stays tracked in the planned commit.
    let r = base.copy("untrack-kept");
    r.put(WORK, &(r.read(WORK) + "done\n"));
    let kept = "src/own/edit.txt";
    r.git(&["rm", "-q", "--cached", kept]);
    let v = r.verify(Flag::Commit).unwrap();
    assert_eq!(v["next"], "done", "{v}");
    assert!(!r.committed().contains(kept), "{kept} was committed: {v}");
    assert!(
        r.git(&["ls-tree", "-r", "--name-only", "HEAD"])
            .lines()
            .any(|l| l == kept),
        "{kept} was deleted from HEAD: {v}"
    );
}

#[test]
fn a_follow_up() {
    let base = Repo::base(Task::FollowUp);
    planned(&base);
    meanwhile(&base, Flag::Commit);
}

#[test]
fn a_task_with_no_files() {
    let base = Repo::base(Task::Whole);
    planned(&base);
    meanwhile(&base, Flag::Commit);
    rewritten(&base, Flag::Commit, "new");
    rewritten(&base, Flag::Commit, "delete-staged");
    refused_path(&base);
    refused_commit(&base, Flag::Commit);
}

/// Free text has no plan to say whose a new file is: it refuses them, but
/// for droppings and records, until `--tracked`.
#[test]
fn free_text() {
    let base = Repo::base(Task::Free);
    let new = |n: &str| matches!(n, "new" | "named" | "move");
    for flag in FLAGS {
        let all = cells(|_, n| n != "old" && !(flag == Flag::Commit && new(n)));
        Run::new(&base, flag, "all", &all).check();
    }
    let run = Run::new(&base, Flag::Commit, "new", &cells(|_, n| new(n)));
    let e = run.r.verify(Flag::Commit).unwrap_err();
    assert!(e.contains("untracked file(s) and no plan"), "{e}");
    run.before.unchanged(&run.r.state(), &run.what);
    meanwhile(&base, Flag::Commit);
    meanwhile(&base, Flag::Tracked);
    rewritten(&base, Flag::Commit, "delete-staged");
    refused_commit(&base, Flag::Tracked);

    // Records alone, before the first commit and with nothing staged.
    let r = base.copy("first");
    r.git(&["update-ref", "-d", "HEAD"]);
    r.git(&["rm", "-rq", "--cached", "."]);
    let v = r.verify(Flag::Tracked).unwrap();
    assert_eq!(v["next"], "done", "{v}");
    let paths = r.git(&["ls-tree", "-r", "--name-only", "HEAD"]);
    let records = ".ktesio/.gitignore\n.ktesio/intents/int-aaaaaa.md\n";
    assert_eq!(paths, records, "{v}");

    // int-15zrzw#ac6: `--tracked` leaves untracked files out, so a staged
    // `--cached` removal of an unignored file commits the deletion.
    let r = base.copy("untrack-kept-tracked");
    r.put(WORK, &(r.read(WORK) + "done\n"));
    let kept = "src/own/edit.txt";
    r.git(&["rm", "-q", "--cached", kept]);
    let v = r.verify(Flag::Tracked).unwrap();
    assert_eq!(v["next"], "done", "{v}");
    assert!(r.committed().contains(kept), "{kept} not committed: {v}");
    assert!(
        !r.git(&["ls-tree", "-r", "--name-only", "HEAD"])
            .lines()
            .any(|l| l == kept),
        "{kept} stayed in HEAD: {v}"
    );
    assert!(r.root().join(kept).is_file());
}

#[test]
fn a_merge() {
    let base = Repo::base(Task::Merge);
    for flag in FLAGS {
        Run::new(&base, flag, "all", &cells(|_, n| n != "old")).check();
    }
    meanwhile(&base, Flag::Commit);
    failing_check(&base);

    // A merge keeps what it staged: unresolved paths can't be put back, and
    // all of it is the merge's anyway. It is still in progress.
    let run = doomed(&base, Flag::Commit, "hook");
    run.r.refuse_commits("");
    run.r.verify(run.flag).unwrap_err();
    let after = run.r.state();
    assert_eq!(run.before.head, after.head);
    assert!(run.before.tree == after.tree);
    run.r.git(&["rev-parse", "--verify", "MERGE_HEAD"]);
}
