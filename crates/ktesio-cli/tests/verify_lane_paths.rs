//! `[verify] commands` that name their paths: one runs when a change is
//! under them, and whenever what changed is not known or can reach it.
//! int-6215cs#ac13, int-6215cs#ac14

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const LANES: &str = r#"commands = [
  "echo all",
  { run = "echo web", paths = ["web", "shared/**/*.css"] },
  { run = "echo api", paths = ["api"] },
]
"#;
const ALL: [&str; 3] = ["echo all", "echo web", "echo api"];

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit: files under `web/`, `api/` and `docs/`,
    /// a command for every change and one for each of the first two.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-lane-paths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.config(LANES);
        for f in ["web/a.js", "api/a.py", "docs/a.md", "tools/a.sh"] {
            r.put(f, "one\n");
        }
        r.put(".gitignore", "**/.ktesio/cache/\n");
        r.commit();
        r
    }
    fn config(&self, verify: &str) {
        self.put(
            "ktesio.toml",
            // No vectors are needed here, and no test may fetch a model.
            &format!("[index]\nmodel = \"off\"\n\n[verify]\nrequire_ac_tests = false\n{verify}"),
        );
    }
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "step"]);
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git_in(&self, args: &[&str], stdin: &str) -> String {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn git(&self, args: &[&str]) -> String {
        self.git_in(args, "")
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        self.run_in("", args, stdin)
    }
    /// `ktb` run in the folder `sub` of the repo.
    fn run_in(&self, sub: &str, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root().join(sub))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// `ktb verify` of `what`, which must pass: the commands it has run or
    /// taken from its cache, and the flag that names those left out.
    fn verify(&self, what: &str) -> (Vec<String>, String) {
        let v = self.ok(&["verify", what, "--json"], "");
        assert_eq!(v["pass"], true, "{v}");
        let ran = v["ran"].as_array().unwrap().iter();
        let left = v["flags"].as_array().into_iter().flatten();
        (
            ran.map(|r| r["cmd"].as_str().unwrap().to_string())
                .collect(),
            left.filter_map(|f| f.as_str()?.strip_prefix("not run, "))
                .collect(),
        )
    }
    /// Puts the tree back as it was committed.
    fn reset(&self) {
        self.git(&["reset", "-q", "--hard"]);
        self.git(&["clean", "-qfd"]);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_command_runs_when_its_files_changed() {
    let r = Repo::new("changed");
    r.put("api/a.py", "two\n");
    let (ran, left) = r.verify("change the api");
    assert_eq!(ran, ["echo all", "echo api"]);
    assert!(
        left.contains("`echo web`") && !left.contains("api"),
        "{left}"
    );
    // A pass that left `web` out is no pass of `web` on this tree.
    r.config(&LANES.replace(
        "{ run = \"echo web\", paths = [\"web\", \"shared/**/*.css\"] }",
        "\"echo web\"",
    ));
    r.commit();
    r.put("docs/a.md", "two\n");
    assert_eq!(r.verify("change the docs").0, ["echo all", "echo web"]);
    r.reset();
    r.config(LANES);
    r.commit();

    // Each way a file under `web` or a glob can change, staged or not.
    let cases: [(&str, &dyn Fn()); 5] = [
        ("edited", &|| r.put("web/a.js", "two\n")),
        ("new", &|| r.put("web/deep/new.js", "new\n")),
        ("glob", &|| r.put("shared/x/y/z.css", "new\n")),
        ("deleted", &|| {
            std::fs::remove_file(r.root().join("web/a.js")).unwrap()
        }),
        ("moved out", &|| {
            r.git(&["mv", "web/a.js", "docs/a.js"]);
        }),
    ];
    for (what, change) in cases {
        change();
        let (ran, left) = r.verify(what);
        assert_eq!(ran, ["echo all", "echo web"], "{what}");
        assert!(left.contains("`echo api`"), "{what}: {left}");
        r.reset();
    }

    // Records alone run nothing, as ever, and name nothing left out.
    r.put(".ktesio/lessons/x.md", "x\n");
    let (ran, left) = r.verify("a record");
    assert!(ran.is_empty() && left.is_empty(), "{ran:?} {left}");
}

#[test]
fn a_change_that_can_reach_every_command_runs_all() {
    let r = Repo::new("reach");
    for f in [
        "ktesio.toml",
        "package.json",
        "Cargo.lock",
        "requirements.txt",
        ".cargo/config.toml",
        "tools/package-lock.json",
        "tools/bun.lockb",
        "tools/go.sum",
    ] {
        let old = std::fs::read_to_string(r.root().join(f)).unwrap_or_default();
        r.put(f, &format!("{old}# two\n"));
        let (ran, left) = r.verify(f);
        assert_eq!(ran, ALL, "{f}");
        assert!(left.is_empty(), "{f}: {left}");
        r.reset();
    }
    // A document at the top, or a plain file elsewhere, is neither.
    for f in ["README.md", "tools/a.sh"] {
        r.put(f, "two\n");
        assert_eq!(r.verify(f).0, ["echo all"], "{f}");
        r.reset();
    }
}

#[test]
fn another_sessions_change_counts() {
    let r = Repo::new("shared");
    let p = r.ok(
        &["plan", "--json"],
        r#"{"tasks": [{"goal": "Change the docs", "files": ["docs/a.md"]}]}"#,
    );
    let task = p["tasks"][0]["id"].as_str().unwrap();
    r.put("docs/a.md", "two\n");
    assert_eq!(r.verify(task).0, ["echo all"]);
    // The checks see the whole tree, so what they cover is the whole tree.
    r.put("web/a.js", "two\n");
    assert_eq!(r.verify(task).0, ["echo all", "echo web"]);
}

#[test]
fn all_run_when_what_changed_is_unknown() {
    // Nothing changed: a check task proves every command.
    let r = Repo::new("unknown");
    let p = r.ok(
        &["plan", "--json"],
        r#"{"tasks": [{"goal": "Every lane passes", "kind": "check"}]}"#,
    );
    let task = p["tasks"][0]["id"].as_str().unwrap();
    assert_eq!(r.verify(task).0, ALL);

    // A repo inside this one: git names its folder, not what changed there.
    r.put("docs/a.md", "two\n");
    r.put("tools/inner/a.txt", "x\n");
    r.git(&["init", "-q", "tools/inner"]);
    let (ran, left) = r.verify("a nested repo");
    assert_eq!(ran, ALL);
    assert!(left.is_empty(), "{left}");

    // A config in a subfolder: git gives paths from the folder above.
    let sub = Repo::new("subfolder");
    let top = sub.root();
    std::fs::create_dir_all(top.join("inner")).unwrap();
    std::fs::rename(top.join("ktesio.toml"), top.join("inner/ktesio.toml")).unwrap();
    std::fs::rename(top.join("web"), top.join("inner/web")).unwrap();
    sub.git(&["add", "-A"]);
    sub.git(&["commit", "-qm", "move"]);
    std::fs::remove_file(top.join("inner/web/a.js")).unwrap();
    let o = sub.run_in("inner", &["verify", "drop a", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["ran"].as_array().unwrap().len(), 3, "{v}");

    // No git at all.
    let bare = Repo::new("no-git");
    std::fs::remove_dir_all(bare.root().join(".git")).unwrap();
    assert_eq!(bare.verify("no git").0, ALL);
}

#[test]
fn a_rule_a_control_or_the_task_still_runs_a_command() {
    let r = Repo::new("rule");
    r.config(&format!(
        "{LANES}\n[[verify.rules]]\npath = \"docs\"\nrequire = [\"web\"]\nlevels = {{ web = \"echo web\" }}\n"
    ));
    r.commit();
    let p = r.ok(
        &["plan", "--json"],
        r#"{"tasks": [{"goal": "Change the docs", "files": ["docs/a.md"], "check": "echo api"}]}"#,
    );
    r.put("docs/a.md", "two\n");
    let (ran, left) = r.verify(p["tasks"][0]["id"].as_str().unwrap());
    assert_eq!(ran, ["echo api", "echo all", "echo web"]);
    assert!(left.is_empty(), "{left}");

    // A control asks for one too: it ran, so it is not named as left out.
    r.config(LANES);
    r.ok(
        &[
            "record",
            "control",
            "--title",
            "The api answers",
            "--check",
            "echo api",
            "--severity",
            "error",
        ],
        "It must.",
    );
    r.commit();
    r.put("docs/a.md", "three\n");
    let (ran, left) = r.verify("change the docs");
    assert_eq!(ran, ["echo all", "echo api"]);
    assert!(
        left.contains("`echo web`") && !left.contains("api"),
        "{left}"
    );
}

#[test]
fn a_command_that_could_never_run_is_refused() {
    let r = Repo::new("refused");
    for (entry, want) in [
        (r#"{ run = "x" }"#, "missing field `paths`"),
        (r#"{ run = "x", path = ["web"] }"#, "unknown field `path`"),
        (r#"{ run = "x", paths = [] }"#, "`paths` is empty"),
        (r#"{ run = " ", paths = ["web"] }"#, "`run` is empty"),
        (r#"{ run = "x", paths = [" "] }"#, "is blank"),
        (
            r#"{ run = "x", paths = ["./web"] }"#,
            "start at the repo root",
        ),
        (
            r#"{ run = "x", paths = ["/web"] }"#,
            "start at the repo root",
        ),
        (
            r#"{ run = "x", paths = ["web/*.{js,ts}"] }"#,
            "only `*` and `**`",
        ),
        (r#"{ run = "x", paths = ["web//src"] }"#, "an empty folder"),
        (
            r#"{ run = "x", paths = ["web/**.js"] }"#,
            "`**` inside a name",
        ),
        (r#"{ run = "x", paths = ["**.js"] }"#, "`**` inside a name"),
        (r#"{ run = "x", paths = ["*.[jt]s"] }"#, "uses `[...]`"),
        ("7", "a [verify] command: a string, or { run"),
    ] {
        r.config(&format!("commands = [{entry}]\n"));
        let o = r.run(&["verify", "x", "--json"], "");
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(3), "{entry}: {err}");
        assert!(
            err.contains("ktesio.toml: ") && err.contains(want),
            "{entry}: {err}"
        );
    }
    // What looks close to those and does match files.
    r.config(
        "commands = [{ run = \"echo web\", paths = [\"web/\", \"app/[id]/**/*.js\", \"app/[slug].js\"] }]\n",
    );
    r.commit();
    for f in ["web/a.js", "app/[id]/x/y.js", "app/[slug].js"] {
        r.put(f, "new\n");
        assert_eq!(r.verify(f).0, ["echo web"], "{f}");
        r.reset();
    }
}

/// A `[verify]` command its paths left out, run for a control, is that
/// control's: the reply says so, and when it fails no way to commit by hand
/// is offered, as for any failing control.
#[test]
fn a_failing_control_is_not_a_command_to_commit_around() {
    let r = Repo::new("guard");
    r.put("tools/lane.sh", "! test -e api/bad\n");
    r.config("commands = [{ run = \"sh tools/lane.sh\", paths = [\"web\"] }]\n");
    std::fs::create_dir(r.root().join(".ktesio")).unwrap();
    let c = r.ok(
        &[
            "record",
            "control",
            "--title",
            "api is never bad",
            "--check",
            "sh tools/lane.sh",
            "--severity",
            "error",
            "--json",
        ],
        "It must not be.",
    );
    r.commit();
    let p = r.ok(
        &["plan", "--json"],
        r#"{"tasks": [{"goal": "Change the api", "files": ["api/bad"], "check": "true"}]}"#,
    );
    let task = p["tasks"][0]["id"].as_str().unwrap();
    r.put("api/bad", "x\n");
    let o = r.run(&["verify", task, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["pass"], false, "{v}");
    let ran = v["ran"].as_array().unwrap();
    let why = format!("control {}", c["id"].as_str().unwrap());
    assert_eq!(ran.last().unwrap()["why"], *why, "{v}");
    let failure = v["failure"].as_str().unwrap();
    assert!(failure.contains("api is never bad"), "{failure}");
    assert!(!failure.contains("commit the work yourself"), "{failure}");
}
