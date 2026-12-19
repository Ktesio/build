//! Commit evidence read by digest, status and the assumption rollback list.

use std::{fs, path::PathBuf, process::Command};

use serde_json::{Value, json};

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn new(name: &str, tracker: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-footer-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        for d in [
            "repo/.ktesio/intents",
            "repo/.ktesio/assumptions",
            "home",
            "apps",
        ] {
            fs::create_dir_all(r.0.join(d)).unwrap();
        }
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        fs::write(
            r.0.join("repo/ktesio.toml"),
            format!(
                "[index]\nmodel = \"off\"\n[trackers]\ntrailers = true\ntrailer = \"{tracker}\"\n"
            ),
        )
        .unwrap();
        for (kind, id, extra, body) in [
            (
                "intent",
                "int-aaaaaa",
                if tracker == "{ref}" {
                    "ref = \"docs/prd.md@FR-56: Refunds\"\n"
                } else {
                    ""
                },
                "ac1: document it",
            ),
            (
                "assumption",
                "asm-aaaaaa",
                "confidence = 0.8\nleash = 3\n",
                "Assumed.",
            ),
        ] {
            fs::write(r.0.join(format!("repo/.ktesio/{kind}s/{id}.md")), format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"Test {kind}\"\ncreated = \"2020-01-01\"\n{extra}+++\n\n{body}\n"
            )).unwrap();
        }
        r.git(&["add", "-A"]);
        r
    }

    fn run(&self, bin: &str, args: &[&str]) -> String {
        let out = Command::new(bin)
            .args(args)
            .current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        self.run("git", args)
    }

    fn commit(&self, msg: &str) {
        self.git(&["commit", "--allow-empty", "--cleanup=verbatim", "-qm", msg]);
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.run(env!("CARGO_BIN_EXE_ktb"), args)).unwrap()
    }

    fn verify_docs(&self, msg: &str) -> (String, String) {
        let plan = json!({"intent": "int-aaaaaa", "tasks": [{
            "goal": "Document v2", "files": ["README.md"], "kind": "docs", "acs": ["ac1"]
        }]});
        fs::write(self.0.join("plan.json"), plan.to_string()).unwrap();
        let p = self.json(&["plan", "--file", "../plan.json", "--json"]);
        let task = p["tasks"][0]["id"].as_str().unwrap();
        fs::write(self.0.join("repo/README.md"), "New arguments\n").unwrap();
        self.git(&["add", "README.md"]);
        let v = self.json(&["verify", task, "--commit", "--message", msg, "--json"]);
        assert_eq!(v["next"], "done", "{v}");
        let body = self.git(&["log", "-1", "--format=%B"]);
        (task.to_owned(), body)
    }

    fn digest(&self) -> Value {
        self.json(&["digest", "--since", "0", "--peek", "--json"])
    }
}

const CLAIM: &str = "Ktesio-Intent: int-aaaaaa\nKtesio-Checks: int-aaaaaa#ac1";

/// int-8638wp#ac1: a grep hit is not a task, even with an exact id.
#[test]
fn ignores_examples_and_invalid_ids() {
    let r = Repo::new("examples", "");
    let lines = format!("Ktesio-Task: tsk-abc123\nKtesio-Assumption: asm-aaaaaa\n{CLAIM}");
    for message in [
        lines.clone(),
        "Ktesio-Task: tsk-abc123".to_string(),
        "Example\n\nKtesio-Task: tsk-abc123\n continued prose".to_string(),
        "Example\n\nKtesio-Intent: int-aaaaaa\nKtesio-Checks: see int-aaaaaa#ac1".to_string(),
        format!("Docs\n\nExample:\n{lines}"),
        format!("Docs\n\n## Examples\n{lines}"),
        format!("Example\n\nThe format looks like this.\n{lines}"),
        format!("Example\n\n{lines}\nThis is only an example."),
        format!("Example\n\n```text\n{lines}\n```"),
        format!("Example\n\n```text\n{lines}\n```\nSigned-off-by: T <t@example.com>"),
        format!("Example\n\nBREAKING CHANGE: see this example\n{lines}"),
        format!("Example\n\n# comment\nThe format looks like this.\n{lines}"),
        "Example\n\nReviewed-by:\nKtesio-Task: tsk-abc123 extra".to_string(),
        format!("Example\n\n~~~text\n\n{lines}"),
        format!("Example\n\n{lines}\n\nAssisted-by: T"),
        format!("Example\n\n    {}", lines.replace('\n', "\n    ")),
    ] {
        r.commit(&message);
    }
    for bad in [
        "",
        "abc123",
        "asm-abc123",
        "tsk-abc12",
        "tsk-abc1234",
        "tsk-abcu12",
        "tsk-ABC123",
        "tsk-abc123 extra",
        "`tsk-abc123`",
    ] {
        r.commit(&format!("Invalid\n\nKtesio-Task: {bad}"));
    }
    let d = r.digest();
    assert_eq!(d["built"], json!([]), "{d}");
    assert_eq!(d["waiting"][0]["commits"], 0, "{d}");
    assert_eq!(r.json(&["status", "--left", "--json"])["left"]["done"], 0);
}

/// int-8638wp#ac2: read the block verify actually joined, including the
/// docs check that status needs to mark the intent done.
#[test]
fn verify_message_round_trips_git_trailer_blocks() {
    for (name, block) in [
        (
            "breaking",
            "BREAKING CHANGE: new arguments\nSigned-off-by: T <t@example.com>",
        ),
        ("empty", "Reviewed-by:"),
        ("label", "Tests:"),
        ("signed-label", "Tests:\nSigned-off-by: T <t@example.com>"),
        ("heading", "## Review\nAssisted-by: T"),
        ("comment", "Reviewed-by: T\n# a comment:"),
        (
            "signed-example",
            "The format looks like this.\nKtesio-Task: tsk-abc123\nKtesio-Assumption: asm-aaaaaa\nSigned-off-by: T <t@example.com>",
        ),
        ("closes", "Closes #193\nSigned-off-by: T <t@example.com>"),
        ("fixes", "Fixes #193\nSigned-off-by: T <t@example.com>"),
    ] {
        let r = Repo::new(name, "");
        r.commit("Start");
        let msg = format!("feat!: v2\n\n{block}");
        let (task, body) = r.verify_docs(&msg);
        assert!(
            body.starts_with(&format!(
                "{msg}{}Ktesio-Task: {task}\n",
                if matches!(name, "label" | "heading" | "signed-example") {
                    "\n\n"
                } else {
                    "\n"
                }
            )),
            "{body}"
        );
        let git_task = r.git(&[
            "log",
            "-1",
            "--format=%(trailers:key=Ktesio-Task,valueonly)",
        ]);
        assert_eq!(git_task.trim(), task, "{body}");
        if name == "signed-label" {
            let credit = r.git(&[
                "log",
                "-1",
                "--format=%(trailers:key=Signed-off-by,valueonly)",
            ]);
            assert_eq!(credit.trim(), "T <t@example.com>", "{body}");
        }
        let d = r.digest();
        assert_eq!(d["built"][0]["task"], task, "{body}");
        assert_eq!(d["waiting"][0]["commits"], 0, "{body}");
        assert_eq!(
            r.json(&["status", "--left", "--json"])["left"]["done"],
            1,
            "{body}"
        );
    }
}

/// int-8638wp#ac1, int-8638wp#ac2: keep one row per squash, in footer order.
#[test]
fn squash_uses_only_the_final_block_for_tasks_and_assumptions() {
    let r = Repo::new("squash", "");
    r.commit("Docs\n\nKtesio-Assumption: asm-aaaaaa\n\nExample only.");
    r.commit("Ship (#12)\n\nKtesio-Task: tsk-111111\nKtesio-Assumption: asm-cccccc\n \t\n\
        Co-Authored-By: T\n <t@example.com>\nKtesio-Task:tsk-222222\nKtesio-Task: tsk-333333\n\
        Ktesio-Assumption:  asm-aaaaaa\nKtesio-Assumption:asm-bbbbbb\nKtesio-Assumption: asm-aaaaaa\n\
        Ktesio-Assumption: asm-abc12u\nKtesio-Assumption: asm-abc123 example\nAssisted-by: Agent (custom)\n\n");
    let d = r.digest();
    assert_eq!(d["built"].as_array().unwrap().len(), 1, "{d}");
    let row = &d["built"][0];
    assert_eq!(row["task"], "tsk-222222", "{row}");
    assert_eq!(
        row["assumptions"],
        json!(["asm-aaaaaa", "asm-bbbbbb", "asm-aaaaaa"])
    );
    assert_eq!(d["waiting"][0]["commits"], 1, "{d}");
    let sha = r.git(&["rev-parse", "HEAD"]);
    let rejected = r.json(&["reject", "asm-aaaaaa", "--note", "No", "--json"]);
    assert_eq!(rejected["commits"], json!([sha.trim()]), "{rejected}");
}

/// int-8638wp#ac2: Git drops the block when the tracker line has no colon.
/// A docs task still claims its checks and appears in the digest.
#[test]
fn tracker_and_credit_keep_the_docs_claim() {
    for (name, template, line) in [
        ("default", "", "Refs ABC-12"),
        ("heading", "", "Refs docs/prd.md@FR-56: Refunds"),
        (
            "custom",
            "Relates to {ref} (issue)",
            "Relates to ABC-12 (issue)",
        ),
    ] {
        let r = Repo::new(name, template);
        r.commit(&format!(
            "Docs (#42)\n\nAssisted-by: My tool\nKtesio-Task: tsk-abc123\n{CLAIM}\n\
             Ktesio-Assumption: asm-aaaaaa\n{line}\nKtesio-Review: correctness\nAI-Credit: Agent"
        ));
        assert!(
            r.git(&["log", "-1", "--format=%(trailers:only)"])
                .trim()
                .is_empty()
        );
        let d = r.digest();
        assert_eq!(d["built"][0]["task"], "tsk-abc123", "{name}: {d}");
        assert_eq!(d["waiting"][0]["commits"], 1, "{name}: {d}");
        let s = r.json(&["status", "--left", "--json"]);
        assert_eq!(s["left"]["done"], 1, "{name}: {s}");
    }
}

/// int-8638wp#ac1: signing an example must never put its file in a rollback.
#[test]
fn signed_prose_is_not_evidence() {
    let r = Repo::new("signed-prose", "");
    r.commit("Start");
    let file = r.0.join("repo/example.md");
    fs::write(&file, "Keep this example.\n").unwrap();
    r.git(&["add", "example.md"]);
    r.commit(&format!(
        "Example\n\nThe format looks like this.\nKtesio-Assumption: asm-aaaaaa\n\
         Ktesio-Task: tsk-abc123\n{CLAIM}\nSigned-off-by: T <t@example.com>"
    ));
    let label = r.0.join("repo/label.md");
    fs::write(&label, "Keep this signed example too.\n").unwrap();
    r.git(&["add", "label.md"]);
    r.commit(&format!(
        "Sample\n\nExample:\nSigned-off-by: T <t@example.com>\n\
         Ktesio-Assumption: asm-aaaaaa\nKtesio-Task: tsk-abc123\n{CLAIM}"
    ));
    let d = r.digest();
    let status = r.json(&["status", "--left", "--json"]);
    let rejected = r.json(&["reject", "asm-aaaaaa", "--note", "No", "--revert", "--json"]);
    assert!(file.exists() && label.exists(), "{rejected}");
    assert_eq!(rejected["commits"], json!([]));
    assert_eq!(d["built"], json!([]));
    assert_eq!(d["waiting"][0]["commits"], 0);
    assert_eq!(status["left"]["done"], 0);
}

/// int-8638wp#ac1, int-8638wp#ac2: a bare tracker placeholder admits the
/// cited intent's full reference, without admitting arbitrary prose.
#[test]
fn bare_tracker_round_trips_the_intents_reference() {
    let r = Repo::new("bare-ref", "{ref}");
    r.commit("Start");
    r.commit(&format!(
        "Example\n\nKtesio-Task: tsk-abc123\n{CLAIM}\nKtesio-Assumption: asm-aaaaaa\n\
         docs/prd.md@FR-56: A different heading"
    ));
    assert_eq!(r.digest()["built"], json!([]));
    assert_eq!(r.json(&["status", "--left", "--json"])["left"]["done"], 0);
    let (task, body) = r.verify_docs("Ship\n\nAssisted-by: T\nKtesio-Assumption: asm-aaaaaa");
    assert!(
        body.lines().any(|l| l == "docs/prd.md@FR-56: Refunds"),
        "{body}"
    );
    let sha = r.git(&["rev-parse", "HEAD"]);
    let d = r.digest();
    assert_eq!(d["built"][0]["task"], task, "{body}\n{d}");
    assert_eq!(d["waiting"][0]["commits"], 1);
    assert_eq!(r.json(&["status", "--left", "--json"])["left"]["done"], 1);
    let rejected = r.json(&["reject", "asm-aaaaaa", "--note", "No", "--revert", "--json"]);
    assert_eq!(rejected["commits"], json!([sha.trim()]), "{rejected}");
    assert!(!r.0.join("repo/README.md").exists());
}
