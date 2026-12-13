//! What verify's commits say: a subject that reads as a phrase, the whole
//! goal in the body when the subject is a cut, and a follow-up on a done
//! task that names what it fixed.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-subject-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
    fn git(&self, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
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
    /// Run, require success, parse stdout as JSON.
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
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// The last commit's subject.
    fn subject(&self) -> String {
        self.git(&["log", "-1", "--format=%s"]).trim().to_string()
    }
    /// The last commit's body, trailers included.
    fn body(&self) -> String {
        self.git(&["log", "-1", "--format=%b"])
    }
    /// A trailer of the last commit, as git parses it.
    fn trailer(&self, key: &str) -> String {
        self.git(&[
            "log",
            "-1",
            &format!("--format=%(trailers:key={key},valueonly)"),
        ])
        .trim()
        .to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The goal heronis.run planned: its first clause is two bytes too long.
const GOAL: &str = "Rename the Ktesio Build skills and agents from kb-* to ktb-* for ktb 0.0.4: ktb init's new files, AGENTS.md, the kit guide and ADR 0009 (dec-n879am)";

fn planned(r: &Repo, kind: &str) -> String {
    r.put("docs/adr-0009.md", "ADR 0009\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "add the ADR"]);
    let p = r.plan(json!({"tasks": [
        {"goal": GOAL, "files": ["AGENTS.md", "docs/adr-0009.md", "src/a.txt"], "check": "true", "kind": kind},
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
    ]}));
    p["tasks"][0]["id"].as_str().unwrap().to_string()
}

/// int-5y8as8#ac1, int-5y8as8#ac2: a goal too long for the subject is cut
/// where it still reads as a phrase, and the body keeps all of it above
/// the trailers.
#[test]
fn a_long_goal_is_cut_to_a_phrase_and_kept_in_the_body() {
    let r = Repo::new("long");
    let t = planned(&r, "docs");
    r.put("src/a.txt", "renamed\n");
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(
        r.subject(),
        "Rename the Ktesio Build skills and agents from kb-* to ktb-*"
    );
    let body = r.body();
    assert!(
        body.starts_with(&format!("{GOAL}\n\nKtesio-Task: {t}\n")),
        "{body}"
    );
    assert_eq!(r.trailer("Ktesio-Task"), t, "git still reads the trailers");

    // A goal that fits is the subject, and the body is the trailers alone.
    let p = r.plan(json!({"tasks": [
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"}
    ]}));
    r.put("src/c.txt", "new\n");
    r.ok(
        &[
            "verify",
            p["tasks"][0]["id"].as_str().unwrap(),
            "--commit",
            "--json",
        ],
        "",
    );
    assert_eq!(r.subject(), "Add c");
    assert!(r.body().starts_with("Ktesio-Task: "), "{}", r.body());
}

/// int-5y8as8#ac3: a review fix committed on a done task says it is one and
/// names the file it changed, not the task's first planned file; a second
/// fix to that file is numbered.
#[test]
fn a_follow_up_names_what_it_fixed() {
    let r = Repo::new("follow");
    let t = planned(&r, "docs");
    r.put("src/a.txt", "renamed\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");

    r.put("docs/adr-0009.md", "ADR 0009, reviewed\n");
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert!(v["flags"].to_string().contains("follow-up"), "{v}");
    assert_eq!(
        r.subject(),
        "Follow-up fix in adr-0009.md: Rename the Ktesio Build skills and agents"
    );
    // int-jvm7xw#ac2: the goal is the done task's, and says so.
    assert!(
        r.body().starts_with(&format!(
            "Follow-up to {t}, which was done before this commit. The task's goal:\n\n{GOAL}\n\n"
        )),
        "{}",
        r.body()
    );
    assert_eq!(r.trailer("Ktesio-Task"), t);

    r.put("docs/adr-0009.md", "ADR 0009, reviewed twice\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix 2 in adr-0009.md: Rename the Ktesio Build skills"
    );

    // Two files, and a record that goes with them, are named in short.
    r.put("docs/adr-0009.md", "ADR 0009, final\n");
    r.put("src/a.txt", "renamed again\n");
    r.ok(
        &[
            "record",
            "decision",
            "--title",
            "Keep the old names in the ADR",
            "--subject",
            "adr-names",
            "--json",
        ],
        "They are history.",
    );
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix in adr-0009.md and a.txt: Rename the Ktesio Build skills"
    );
}

/// int-5y8as8#ac1, int-5y8as8#ac3: in a repo with Conventional Commits the
/// type comes first and the cut leaves room for it; a follow-up keeps the
/// task's type.
#[test]
fn conventional_subjects_keep_their_type() {
    let r = Repo::new("conventional");
    for (i, s) in [
        "feat: one",
        "fix: two",
        "docs: three",
        "chore: four",
        "feat: five",
    ]
    .iter()
    .enumerate()
    {
        r.put("src/a.txt", &format!("{i}\n"));
        r.git(&["commit", "-qam", s]);
    }
    let t = planned(&r, "docs");
    r.put("src/a.txt", "renamed\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs: rename the Ktesio Build skills and agents from kb-* to ktb-*"
    );
    r.put("docs/adr-0009.md", "ADR 0009, reviewed\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs: follow-up fix in adr-0009.md: rename the Ktesio Build skills"
    );
}
