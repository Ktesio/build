//! `status` next and left: what's left and what's next, from committed data.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-progress-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let bin = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let r = Repo { dir, path };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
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
    fn write(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    fn ktb_in(&self, dir: &Path, args: &[&str], stdin: &str, path: &str) -> Value {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .current_dir(dir)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut ch = c.spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = ch.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn ktb(&self, args: &[&str], stdin: &str) -> Value {
        self.ktb_in(&self.root(), args, stdin, &self.path)
    }
    fn intent(&self, title: &str, links: &[&str], body: &str) -> String {
        let mut a = vec!["record", "intent", "--title", title];
        for l in links {
            a.push("--link");
            a.push(l);
        }
        self.ktb(&a, body)["id"].as_str().unwrap().to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn next(v: &Value) -> (String, String) {
    (
        v["next"]["cmd"].as_str().unwrap_or("").to_string(),
        v["next"]["why"].as_str().unwrap_or("").to_string(),
    )
}

/// int-mjp867#ac1, int-s3y4vp#ac1, int-f3jana#ac2, int-f3jana#ac3, int-3naq4k#ac1: a brownfield repo just
/// after init has no records, yet status still says what's next and why.
#[test]
fn brownfield_without_records() {
    let r = Repo::new("brown");
    r.write("README.md", "# app\n\n- [ ] ship the export\n");
    r.write(
        "src/lib.rs",
        "// TODO: real parser\npub fn parse() {}\n#[ignore]\nfn slow() {}\n",
    );
    r.write(".github/pull_request_template.md", "- [ ] tests pass\n");
    r.write("src/env.rs", "// TODO: rotate the api_key\n");
    r.write("docs/a:b.md", "* [ ] colon in the path\n");
    r.commit("start");
    r.ktb(&["init", "--host", "claude"], "");

    let st = r.ktb(&["status"], "");
    let (cmd, why) = next(&st);
    assert!(cmd.starts_with("/ktb-shape"), "{st}");
    assert!(
        why.contains("2 markers") && why.contains("1 skipped test,"),
        "{why}"
    );
    assert!(st.get("left").is_none(), "left only on request: {st}");

    let left = r.ktb(&["status", "--left"], "");
    let l = &left["left"];
    let sig = |k: &str| {
        l["signals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["kind"] == k)
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(sig("marker")["n"], 2, "{l}");
    let tops = sig("marker")["top"].to_string();
    assert!(tops.contains("src/lib.rs:1: // TODO: real parser"), "{l}");
    assert!(
        tops.contains("src/env.rs:1: (line hidden"),
        "secrets are not echoed: {l}"
    );
    assert_eq!(sig("skipped-test")["n"], 1, "{l}");
    assert_eq!(
        sig("unchecked")["n"],
        2,
        "template checklists are skipped: {l}"
    );
    assert!(
        sig("unchecked")["top"]
            .to_string()
            .contains("docs/a:b.md:1:"),
        "{l}"
    );
    assert_eq!(
        l["missing"],
        serde_json::json!(["LICENSE", "CHANGELOG", "CI"]),
        "{l}"
    );

    std::fs::create_dir_all(r.root().join("_bmad")).unwrap();
    let st = r.ktb(&["status"], "");
    assert_eq!(next(&st).0, "ktb import --from bmad", "{st}");
    // Once anything is recorded, import is no longer the next step.
    r.ktb(
        &["record", "decision", "--title", "Keep the parser"],
        "Why.",
    );
    let st = r.ktb(&["status"], "");
    assert!(next(&st).0.starts_with("/ktb-shape"), "{st}");
}

/// A self-link is ignored; a real cycle names the intents to untangle.
#[test]
fn links_that_loop() {
    let r = Repo::new("loop");
    r.write("src/lib.rs", "pub fn f() {}\n");
    r.commit("start");
    r.ktb(&["init", "--host", "claude"], "");
    let a = r.intent("A", &[], "ac1: x\n");
    let p = r.root().join(format!(".ktesio/intents/{a}.md"));
    let t = std::fs::read_to_string(&p).unwrap();
    let linked = t.replacen("+++\n", &format!("+++\nlinks = [\"depends_on:{a}\"]\n"), 1);
    std::fs::write(&p, linked).unwrap();
    let st = r.ktb(&["status"], "");
    assert_eq!(
        next(&st).0,
        format!("/ktb-build {a}"),
        "self-link ignored: {st}"
    );
    let b = r.intent("B", &[&format!("depends_on:{a}")], "ac1: x\n");
    let t = std::fs::read_to_string(&p).unwrap();
    std::fs::write(
        &p,
        t.replace(&format!("depends_on:{a}"), &format!("depends_on:{b}")),
    )
    .unwrap();
    let st = r.ktb(&["status"], "");
    let (cmd, why) = next(&st);
    assert!(
        cmd.starts_with("ktb recall ") && cmd.contains(&a) && cmd.contains(&b),
        "{st}"
    );
    assert!(why.contains("cycle"), "{why}");
}

/// int-mjp867#ac2, int-mjp867#ac3, int-s3y4vp#ac2, int-s3y4vp#ac3, int-f3jana#ac1: a goal's progress comes
/// from test citations and trailers; a fresh clone reports the same.
#[test]
fn goal_progress_is_derived() {
    let r = Repo::new("goal");
    r.write("src/lib.rs", "pub fn f() {}\n");
    r.commit("start");
    r.ktb(&["init", "--host", "codex"], "");
    let a = r.intent("Export CSV", &[], "Why.\nac1: a file\nac2: a header row\n");
    let b = r.intent("Import CSV", &[], "Why.\nac1: rows load\n");
    let c = r.intent("Docs for CSV", &[], "No checks here.");
    let goal = r.intent(
        "CSV round trip",
        &[
            &format!("depends_on:{a}"),
            &format!("depends_on:{b}"),
            &format!("depends_on:{c}"),
        ],
        "The goal.",
    );
    r.commit("shape");

    let st = r.ktb(&["status"], "");
    let (cmd, why) = next(&st);
    assert_eq!(cmd, format!("$ktb-build {a}"), "codex skill syntax: {st}");
    assert!(why.contains(&format!("part of {goal} (0/3 done)")), "{why}");
    assert!(why.contains("missing ac1 ac2"), "{why}");

    // One check cited: a is started and still next, b waits.
    r.write("tests/export.rs", &format!("// {a}#ac1\n"));
    r.commit("export file");
    let left = r.ktb(&["status", "--left"], "");
    let ls = left["left"]["intents"].as_array().unwrap().clone();
    let ids: Vec<&str> = ls.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        vec![a.as_str(), b.as_str(), c.as_str(), goal.as_str()],
        "build order: {left}"
    );
    assert_eq!(
        (ls[0]["state"].as_str(), ls[0]["acs"].as_str()),
        (Some("doing"), Some("1/2"))
    );
    assert_eq!(ls[0]["missing"], serde_json::json!(["ac2"]));
    assert_eq!(ls[3]["parts"], "0/3");
    assert_eq!(next(&left).0, format!("$ktb-build {a}"));

    r.write(
        "tests/export.rs",
        &format!("// {a}#ac1\n// {a}#ac2\n// {b}#ac1\n"),
    );
    r.commit("export and import");
    let st = r.ktb(&["status"], "");
    assert_eq!(next(&st).0, format!("$ktb-build {c}"), "{st}");

    // An intent without checks is done once a commit carries it.
    r.write("docs/csv.md", "CSV.\n");
    r.commit(&format!("docs\n\nKtesio-Intent: {c}"));
    let st = r.ktb(&["status", "--left"], "");
    assert_eq!(st["left"]["done"], 4, "{st}");
    assert_eq!(st["left"]["intents"], serde_json::json!([]), "{st}");
    assert_eq!(next(&st).0, "$ktb-shape", "{st}");

    // A fresh clone has no run state and says the same.
    let clone = r.dir.join("clone");
    r.git(&[
        "clone",
        "-q",
        r.root().to_str().unwrap(),
        clone.to_str().unwrap(),
    ]);
    let st2 = r.ktb_in(&clone, &["status", "--left"], "", &r.path);
    assert_eq!(st2["next"], st["next"]);
    assert_eq!(st2["left"]["done"], 4);
}

/// int-mjp867#ac4, int-s3y4vp#ac4: a newer open slice with planned tasks is resumed first.
#[test]
fn open_slice_is_resumed() {
    let r = Repo::new("slice");
    r.write("src/lib.rs", "pub fn f() {}\n");
    r.commit("start");
    r.ktb(&["init", "--host", "claude"], "");
    let a = r.intent("Export CSV", &[], "Why.\nac1: a file\n");
    let plan = serde_json::json!({
        "intent": a,
        "tasks": [{"goal": "Write the CSV writer", "files": ["src/lib.rs"], "check": "true"}]
    });
    let p = r.ktb(&["plan"], &plan.to_string());
    let slice = p["slice"].as_str().unwrap();
    let st = r.ktb(&["status"], "");
    let (cmd, why) = next(&st);
    assert_eq!(cmd, format!("ktb run {slice}"), "{st}");
    assert!(why.contains(&format!("1 planned task(s) for {a}")), "{why}");
}

/// int-mjp867#ac5, int-s3y4vp#ac5: status spawns at most two git processes
/// on `main` or `master`, with or without left, and three on another
/// branch. Wall time is checked by scripts/cold-start.py.
#[test]
fn status_spawns_at_most_two_git() {
    let r = Repo::new("gitcount");
    r.write("src/lib.rs", "// TODO: x\n");
    r.commit("start");
    r.ktb(&["init", "--host", "claude"], "");
    let a = r.intent("A", &[], "ac1: x\n");
    r.intent("Goal", &[&format!("depends_on:{a}")], "Goal.");
    let shim = r.dir.join("shim");
    std::fs::create_dir_all(&shim).unwrap();
    let real = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let log = r.dir.join("git.log");
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\nexec '{}' \"$@\"\n",
        log.display(),
        real.trim()
    );
    std::fs::write(shim.join("git"), script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(shim.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", shim.display(), r.path);
    r.git(&["branch", "-M", "main"]);
    for (branch, most) in [("main", 2), ("feat", 3)] {
        if branch != "main" {
            r.git(&["switch", "-q", "-c", branch]);
        }
        for args in [&["status"][..], &["status", "--left"][..]] {
            let _ = std::fs::remove_file(&log);
            r.ktb_in(&r.root(), args, "", &path);
            let n = std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .count();
            assert!(n <= most, "{branch} {args:?}: {n} git processes");
        }
    }
}

/// int-f3jana#ac4: a big left reply still fits the reply budget.
#[test]
fn left_fits_the_reply_budget() {
    let r = Repo::new("budget");
    let mut src = String::new();
    for i in 0..200 {
        src.push_str(&format!(
            "// TODO: item {i} with a long explanation of what is missing here and why it matters\n"
        ));
    }
    r.write("src/lib.rs", &src);
    r.commit("start");
    r.ktb(&["init", "--host", "claude"], "");
    for i in 0..30 {
        r.intent(
            &format!("Intent number {i} with a fairly long outcome title for the budget test"),
            &[],
            "ac1: x\nac2: y\nac3: z\nac4: w\n",
        );
    }
    let st = r.ktb(&["status", "--left"], "");
    assert_eq!(st["left"]["more"], 10, "{st}");
    let t = ktesio_model::est_tokens(&st.to_string());
    let budget = ktesio_model::Budgets::default().reply as usize;
    assert!(t < budget, "left reply ~{t} tokens, budget {budget}");
}

/// int-8ma5jp#ac1, int-8ma5jp#ac2: ktb-shape finds gaps with `left` and
/// writes a goal intent; ktb-help shows `next` instead of its own rules.
#[test]
fn skills_use_left_and_next() {
    let skill = |n: &str| {
        ktesio_hosts::SKILLS
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, b)| *b)
            .unwrap()
    };
    let shape = skill("ktb-shape");
    assert!(shape.contains("`left: true`") && shape.contains("`scope: \"all\"`"));
    assert!(shape.contains("**goal** intent") && shape.contains("`depends_on:<id>`"));
    let help = skill("ktb-help");
    assert!(help.contains("Its `next` is the one action"));
    assert!(
        !help.contains("first match wins"),
        "ktb-help keeps no rules of its own"
    );
}
