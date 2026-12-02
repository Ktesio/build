//! `plan` sizes a task by how many files it changes, not by their whole
//! length; the modules that use those files count only when the task may
//! change what they use; and with no outcomes for a kind `why` says so
//! rather than calling the kind new to the repo (int-4rf5s5).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

/// Modules that call into the two long files.
const USERS: usize = 14;

impl Repo {
    /// A git repo with two long source files that 14 modules use, a long
    /// docs page, Ktesio Build set up, no model, and the index synced.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-plan141-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        let filler = |n: usize| "// A line of the module's long history.\n".repeat(n);
        r.put(
            "src/registry.rs",
            &format!("pub fn register_widget() {{}}\n{}", filler(3200)),
        );
        r.put(
            "src/cli/run.rs",
            &format!("pub fn run_command() {{}}\n{}", filler(2900)),
        );
        r.put("docs/runs.md", &"A line of the runs page.\n".repeat(900));
        r.put("src/short.rs", "pub fn short_helper() {}\n");
        for i in 0..USERS {
            r.put(
                &format!("src/user{i}.rs"),
                &format!("fn user{i}() {{\n    register_widget();\n    run_command();\n}}\n"),
            );
        }
        r.git(&["add", "-A"]);
        r.git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "start",
        ]);
        r.ok(&["sync", "--json"], "");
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
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that reads no stdin may close it first.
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
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The one task `plan` returns for `task`.
    fn plan(&self, task: Value) -> Value {
        let v = self.ok(&["plan", "--json"], &json!({"tasks": [task]}).to_string());
        v["tasks"][0].clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn why(t: &Value) -> Vec<String> {
    t["why"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

const FILES: [&str; 3] = ["src/cli/run.rs", "src/registry.rs", "docs/runs.md"];

/// int-4rf5s5#ac1, int-4rf5s5#ac2, int-4rf5s5#ac4: the reported shape, a
/// feature over three long files that many modules use, is `balanced`:
/// three files make it medium whatever their length, and the dependents
/// are named but not scored.
#[test]
fn a_feature_in_long_central_files_is_balanced() {
    let r = Repo::new("feature");
    let t = r.plan(json!({
        "goal": "Reconcile reference covers source and note; docs say who submitted it",
        "kind": "feature",
        "files": FILES,
        "check": "true",
    }));
    let w = why(&t);
    assert_eq!(t["tier"], "balanced", "{w:?}");
    // A score of 1 is just past a boundary: triage is asked, as before.
    assert_eq!(t["needs_triage"], true, "{w:?}");
    assert!(w.contains(&"medium: 3 files".to_string()), "{w:?}");
    assert!(
        w.contains(&format!(
            "{USERS} dependent modules, not scored for a feature task"
        )),
        "{w:?}"
    );
    assert!(
        !w.iter()
            .any(|x| x.starts_with("large") || x.contains("blast radius")),
        "{w:?}"
    );
}

/// int-4rf5s5#ac2, int-4rf5s5#ac4: the same files as a refactor, which
/// may change what the dependents call, keep them in the score; so does
/// a feature whose files carry a `public-api` tag.
#[test]
fn interface_changes_keep_the_blast_radius() {
    let r = Repo::new("refactor");
    let t = r.plan(json!({
        "goal": "Split the registry and the run command into smaller parts",
        "kind": "refactor",
        "files": FILES,
        "check": "true",
    }));
    let w = why(&t);
    assert_eq!(t["tier"], "deep", "{w:?}");
    assert!(
        w.contains(&format!("wide blast radius: {USERS} dependent modules")),
        "{w:?}"
    );

    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[guard]\nrisk = { public-api = [\"src/registry.rs\"] }\n",
    );
    let t = r.plan(json!({
        "goal": "Let the registry take a widget name",
        "kind": "feature",
        "files": ["src/registry.rs"],
        "check": "true",
    }));
    let w = why(&t);
    assert!(
        w.contains(&format!("wide blast radius: {USERS} dependent modules")),
        "{w:?}"
    );
}

/// int-4rf5s5#ac1: one long file alone is medium, never large, and a
/// short file is no size at all.
#[test]
fn file_length_alone_is_at_most_medium() {
    let r = Repo::new("long");
    let t = r.plan(json!({
        "goal": "Correct the widget count in the registry",
        "kind": "fix",
        "files": ["src/registry.rs"],
        "check": "true",
    }));
    let w = why(&t);
    assert!(
        w.contains(&"medium: 1 file, 3201 lines".to_string()),
        "{w:?}"
    );
    assert!(!w.iter().any(|x| x.starts_with("large")), "{w:?}");

    // Just under 3,000 lines is no size.
    let t = r.plan(json!({
        "goal": "Correct the command's exit code",
        "kind": "fix",
        "files": ["src/cli/run.rs"],
        "check": "true",
    }));
    let w = why(&t);
    assert!(
        !w.iter()
            .any(|x| x.starts_with("medium") || x.starts_with("large")),
        "{w:?}"
    );

    let t = r.plan(json!({
        "goal": "Correct the helper's name",
        "kind": "fix",
        "files": ["src/short.rs"],
        "check": "true",
    }));
    let w = why(&t);
    assert_eq!(t["tier"], "fast", "{w:?}");
    assert!(
        !w.iter()
            .any(|x| x.starts_with("medium") || x.starts_with("large")),
        "{w:?}"
    );
}

/// int-4rf5s5#ac3: with no outcomes for the kind, `why` says so; a
/// teammate's shared outcome for it removes the line.
#[test]
fn no_outcomes_is_not_a_new_kind() {
    let r = Repo::new("kind");
    let task = json!({
        "goal": "Reconcile reference covers source and note",
        "kind": "feature",
        "files": ["src/cli/run.rs"],
        "check": "true",
    });
    let w = why(&r.plan(task.clone()));
    assert!(
        w.contains(&"no feature outcomes recorded yet".to_string()),
        "{w:?}"
    );
    assert!(!w.iter().any(|x| x.contains("new task kind")), "{w:?}");

    r.put(
        ".ktesio/learned/mbr-mate01.toml",
        "member = \"mbr-mate01\"\n[[row]]\nkind = \"feature\"\ntier = \"balanced\"\nn = 1\nfirst = 1\ntokens = 0\nusd = 0.0\n",
    );
    let w = why(&r.plan(task));
    assert!(!w.iter().any(|x| x.contains("outcomes")), "{w:?}");
}
