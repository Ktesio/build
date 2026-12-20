//! The paths that can prove an acceptance check to verify and status.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
    intent: String,
    ktb_env: Vec<(&'static str, &'static str)>,
}

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-citations-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut r = Self {
            dir,
            intent: String::new(),
            ktb_env: Vec::new(),
        };
        std::fs::create_dir(r.dir.join("home")).unwrap();
        std::fs::create_dir(r.dir.join("repo")).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.name", "Test"]);
        r.git(&["config", "user.email", "test@example.com"]);
        r.git(&["config", "commit.gpgSign", "false"]);
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\nskip = [\"extern\"]\n[verify]\ncommands = [\"true\"]\n",
        );
        r.put(".gitignore", ".ktesio/cache/\n");
        std::fs::create_dir(r.dir.join("repo/.ktesio")).unwrap();
        let v = r.ktb(
            &["record", "intent", "--title", "Add rows"],
            "ac1: rows add up\n",
        );
        r.intent = v["id"].as_str().unwrap().to_owned();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }

    fn command(&self, bin: &str) -> Command {
        let mut cmd = Command::new(bin);
        cmd.current_dir(self.dir.join("repo"))
            .env_clear()
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)));
        cmd
    }

    fn put(&self, path: &str, body: &str) {
        let file = self.dir.join("repo").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, body).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.command("git").args(args).output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }

    fn ktb(&self, args: &[&str], input: &str) -> Value {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .envs(self.ktb_env.iter().copied())
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{args:?}: {o:?}"))
    }

    fn plan(&self, kind: &str, path: &str) -> String {
        let p = json!({"intent": self.intent, "tasks": [{
            "goal": "Add rows", "kind": kind, "files": [path], "acs": ["ac1"], "check": "true"
        }]});
        let v = self.ktb(&["plan"], &p.to_string());
        v["tasks"][0]["id"].as_str().unwrap().to_owned()
    }

    fn assert_missing(&self, v: &Value) {
        assert_eq!(v["pass"], false, "{v}");
        assert!(
            v["failure"]
                .as_str()
                .unwrap()
                .contains(&format!("no test referencing them: {}#ac1", self.intent)),
            "{v}"
        );
    }

    fn assert_done(&self, task: &str) {
        let v = self.ktb(&["verify", task, "--commit"], "");
        assert_eq!(v["next"], "done", "{v}");
        let st = self.ktb(&["status", "--left"], "");
        assert_eq!(st["left"]["done"], 1, "{st}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-875yf7#ac1: even a staged file under a managed root cannot prove a code change.
#[test]
fn managed_citations_do_not_authorize_a_commit() {
    for root in [".ktesio", ".agents", ".claude", ".codex"] {
        let r = Repo::new(root);
        let task = r.plan("fix", "rows.rs");
        r.put("rows.rs", "fn rows() {}\n");
        let path = format!("{root}/example/test.rs");
        r.put(&path, &format!("// {}#ac1\n", r.intent));
        r.git(&["add", &path]);
        let head = r.git(&["rev-parse", "HEAD"]);
        let st = r.ktb(&["status", "--left"], "");
        assert_eq!(st["left"]["intents"][0]["acs"], "0/1", "{root}: {st}");
        let v = r.ktb(&["verify", &task, "--commit"], "");
        r.assert_missing(&v);
        assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
    }
}

/// int-875yf7#ac2: validate the content a successful control leaves behind.
#[test]
fn control_removing_the_only_citation_blocks_commit() {
    let r = Repo::new("rewrite");
    let task = r.plan("fix", "rows.rs");
    r.ktb(
        &[
            "record",
            "control",
            "--title",
            "Rewrite rows",
            "--check",
            "echo 'fn rows() {}' > rows.rs",
            "--severity",
            "error",
        ],
        "Regenerate rows.\n",
    );
    r.put("rows.rs", &format!("// {}#ac1\nfn rows() {{}}\n", r.intent));
    let head = r.git(&["rev-parse", "HEAD"]);
    let v = r.ktb(&["verify", &task, "--commit"], "");
    assert_eq!(
        std::fs::read_to_string(r.dir.join("repo/rows.rs")).unwrap(),
        "fn rows() {}\n"
    );
    r.assert_missing(&v);
    assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
}

/// int-875yf7#ac1: literal pathspecs must not let managed examples prove a task.
#[test]
fn literal_pathspecs_ignore_managed_citations() {
    let mut r = Repo::new("literal-managed");
    let task = r.plan("fix", "rows.rs");
    r.put("rows.rs", "fn rows() {}\n");
    r.put(".agents/example.rs", &format!("// {}#ac1\n", r.intent));
    r.git(&["add", ".agents/example.rs"]);
    let head = r.git(&["rev-parse", "HEAD"]);
    r.ktb_env.push(("GIT_LITERAL_PATHSPECS", "1"));
    let v = r.ktb(&["verify", &task], "");
    // An explicit index makes status fall back to a full grep.
    r.ktb_env.push(("GIT_INDEX_FILE", ".git/index"));
    let st = r.ktb(&["status", "--left"], "");
    assert_eq!(st["left"]["intents"][0]["acs"], "0/1", "{st}, verify: {v}");
    r.assert_missing(&v);
    r.ktb_env.pop();
    r.assert_missing(&r.ktb(&["verify", &task, "--commit"], ""));
    assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
}

/// int-875yf7#ac2: both incremental and full scans must find a real citation.
#[test]
fn literal_pathspecs_keep_real_citations() {
    let mut r = Repo::new("literal-real");
    let path = "extern/add [rows].sh";
    let task = r.plan("fix", path);
    let script = format!("# {}#ac1\ntrue\n", r.intent);
    r.put(path, &script);
    r.git(&["add", path]);
    r.ktb_env.push(("GIT_LITERAL_PATHSPECS", "1"));
    let st = r.ktb(&["status", "--left"], "");
    // A real staged citation counts as coverage before verify commits it.
    assert_eq!(st["left"]["done"], 0, "{st}");
    assert_eq!(st["left"]["intents"][0]["acs"], "1/1", "{st}");
    assert_eq!(st["left"]["intents"][0]["uncommitted"], json!(["ac1"]));
    r.assert_done(&task);
    assert_eq!(r.git(&["show", &format!("HEAD:{path}")]), script);
    r.ktb_env.push(("GIT_INDEX_FILE", ".git/index"));
    let st = r.ktb(&["status", "--left"], "");
    assert_eq!(st["left"]["done"], 1, "{st}");
}

/// int-875yf7#ac2: no test directory convention, and index skips only affect signals.
#[test]
fn staged_inline_and_skipped_tests_count_after_commit() {
    for (name, path) in [("inline", "src/rows.rs"), ("skip", "extern/rows.rs")] {
        let r = Repo::new(name);
        let task = r.plan("fix", path);
        r.put(
            path,
            &format!(
                "#[test] // {}#ac1\nfn adds() {{ assert_eq!(1 + 1, 2); }}\n",
                r.intent
            ),
        );
        r.git(&["add", path]);
        r.assert_done(&task);
        assert!(
            !r.git(&["log", "-1", "--format=%B"])
                .contains("Ktesio-Checks:")
        );
    }
}

/// int-875yf7#ac2: a script must reach the commit, even if it predates the slice.
#[test]
fn omitted_untracked_test_cannot_be_the_only_evidence() {
    for before in [false, true] {
        let r = Repo::new(if before { "old" } else { "new" });
        let path = "checks/rows.sh";
        let script = format!("# {}#ac1\ntest 2 = 2\n", r.intent);
        if before {
            r.put(path, &script);
        }
        let task = r.plan("fix", "rows.rs");
        r.put("rows.rs", "fn rows() {}\n");
        if !before {
            r.put(path, &script);
        }
        let head = r.git(&["rev-parse", "HEAD"]);
        let v = r.ktb(&["verify", &task, "--commit"], "");
        assert_eq!(v["next"], "pause", "before={before}: {v}");
        assert!(v["failure"].as_str().unwrap().contains(path), "{v}");
        assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
        r.git(&["add", path]);
        r.assert_done(&task);
        assert_eq!(r.git(&["show", "HEAD:checks/rows.sh"]), script);
    }
}

/// int-875yf7#ac1, int-875yf7#ac2: an unchanged test can prove the task.
/// An untracked host example cannot hold its commit as omitted evidence.
#[test]
fn existing_tracked_script_counts_and_host_examples_do_not() {
    let r = Repo::new("tracked");
    let script = format!("# {}#ac1\ntrue\n", r.intent);
    r.put("checks/add rows.sh", &script);
    r.git(&["add", "checks/add rows.sh"]);
    r.git(&["commit", "-qm", "test"]);
    let task = r.plan("fix", "rows.rs");
    r.put("rows.rs", "fn rows() {}\n");
    r.put(".agents/example.sh", &script);
    r.assert_done(&task);
    assert_eq!(r.git(&["ls-files", ".agents/example.sh"]), "");
}

/// int-875yf7#ac2: a second copy from before the plan is unnecessary.
#[test]
fn old_untracked_copy_does_not_hold_a_real_citation() {
    let r = Repo::new("copy");
    let script = format!("# {}#ac1\ntrue\n", r.intent);
    r.put("draft.sh", &script);
    let task = r.plan("fix", "rows.sh");
    r.put("rows.sh", &script);
    r.assert_done(&task);
    assert_eq!(r.git(&["ls-files", "draft.sh"]), "");
}

/// int-875yf7#ac2: a file created by the check misses the initial change list.
#[test]
fn untracked_output_of_the_check_cannot_authorize_the_commit() {
    for (name, stage) in [
        ("output", ""),
        ("stage", " && git add generated.sh"),
        ("tracked", ""),
    ] {
        let r = Repo::new(name);
        if name == "tracked" {
            r.put("generated.sh", "echo old\n");
            r.git(&["add", "generated.sh"]);
            r.git(&["commit", "-qm", "add helper"]);
        }
        let p = json!({"intent": r.intent, "tasks": [{
            "goal": "Add rows", "kind": "fix", "files": ["rows.rs"], "acs": ["ac1"],
            "check": format!("echo '# {}#ac1' > generated.sh{stage}", r.intent)
        }]});
        let v = r.ktb(&["plan"], &p.to_string());
        let task = v["tasks"][0]["id"].as_str().unwrap();
        r.put("rows.rs", "fn rows() {}\n");
        let head = r.git(&["rev-parse", "HEAD"]);
        let v = r.ktb(&["verify", task, "--commit"], "");
        assert_eq!(v["next"], "pause", "{v}");
        assert_eq!(v["left_out"], json!(["generated.sh"]), "{v}");
        assert!(
            v["failure"].as_str().unwrap().contains("generated.sh"),
            "{v}"
        );
        assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
    }
}

/// int-875yf7#ac2: only docs and chores can claim the check in a trailer.
#[test]
fn docs_and_chores_still_claim_checks_in_trailers() {
    for kind in ["docs", "chore"] {
        let r = Repo::new(kind);
        let task = r.plan(kind, "CHANGELOG.md");
        r.put("CHANGELOG.md", "Added rows.\n");
        r.assert_done(&task);
        assert!(
            r.git(&["log", "-1", "--format=%B"])
                .contains(&format!("Ktesio-Checks: {}#ac1", r.intent))
        );
    }
}
