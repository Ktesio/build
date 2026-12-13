//! `ktb pack tsk-...`: a planned task's pack holds that task (goal, files,
//! check, intent, its acceptance checks) and the records it rests on, not a
//! search for the id's text (#230). Cites int-a9tm84.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build set up and three modules.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-pack-task-{name}-{}", std::process::id()));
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
        r.put(
            "src/pay.rs",
            "//! Transfers between accounts.\npub fn post_transfer(cents: i64) -> i64 { cents }\n",
        );
        r.put(
            "src/report.rs",
            "//! Monthly statements.\npub fn monthly_statement() -> String { String::new() }\n",
        );
        r.put(
            "src/audit.rs",
            "//! The audit trail.\npub fn audit_entry(what: &str) -> String { what.into() }\n",
        );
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
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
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
    /// Write a record; its id.
    fn record(&self, args: &[&str], body: &str) -> String {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        self.ok(&a, body)["id"].as_str().unwrap().to_string()
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    fn pack(&self, task: &str, tier: &str) -> Value {
        self.ok(&["pack", task, "--tier", tier, "--json"], "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The text of one `## ` section of a pack, without its heading.
fn section<'a>(pack: &'a str, title: &str) -> &'a str {
    let Some(start) = pack.find(&format!("\n## {title}\n")) else {
        return "";
    };
    let rest = &pack[start + title.len() + 5..];
    &rest[..rest.find("\n## ").map_or(rest.len(), |e| e + 1)]
}

/// The fee intent, a decision it rests on, one unrelated decision and one
/// planned task (with an assumed call); (intent, decision, asm, task, slice).
fn planned(r: &Repo) -> (String, String, String, String, String) {
    let dec = r.record(
        &["decision", "--title", "Fees round down to whole cents"],
        "Any fee is computed in cents and rounded down. Why: no customer pays a fraction.\n",
    );
    r.record(
        &[
            "decision",
            "--title",
            "Statements are sent on the first day of the month",
            "--path",
            "src/report.rs",
        ],
        "Monthly statements go out on the first. Why: one run a month.\n",
    );
    let link = format!("depends_on:{dec}");
    let int = r.record(
        &["intent", "--title", "Charge a fee on transfers", "--link", &link],
        "Transfers cost the bank money.\n\nOut of scope: refunds.\n\nac1: a transfer of 10000 cents is charged 100 cents.\nac2: a transfer under 100 cents is free.\n",
    );
    let p = r.plan(json!({
        "intent": int,
        "tasks": [{"goal": "Charge one percent on every transfer", "files": ["src/pay.rs"],
                   "check": "true", "acs": ["ac1"]}],
        "calls": [{"text": "Keep the fee in the same currency as the transfer", "confidence": 0.9,
                   "recommend": "Keep the fee in the same currency as the transfer"}]
    }));
    assert_eq!(p["calls"][0]["policy"], "assume", "{p}");
    (
        int,
        dec,
        p["calls"][0]["id"].as_str().unwrap().to_string(),
        p["tasks"][0]["id"].as_str().unwrap().to_string(),
        p["slice"].as_str().unwrap().to_string(),
    )
}

#[test]
fn a_task_id_packs_the_task() {
    let r = Repo::new("task");
    let (int, dec, asm, tsk, _) = planned(&r);
    let out = r.pack(&tsk, "deep");
    let pack = out["pack"].as_str().unwrap();

    // int-a9tm84#ac1: the task itself, with the text of the checks it covers.
    let task = section(pack, "Task");
    for want in [
        tsk.as_str(),
        "Charge one percent on every transfer",
        "files: src/pay.rs",
        "`true`",
        &format!("intent: {int} Charge a fee on transfers"),
        &format!("{int}#ac1: a transfer of 10000 cents is charged 100 cents."),
    ] {
        assert!(task.contains(want), "{want:?} not under Task:\n{pack}");
    }
    assert!(!task.contains("ac2"), "only the task's checks:\n{task}");
    // int-a9tm84#ac1: the task's files are the code in scope.
    let code = section(pack, "Code in scope");
    assert!(code.contains("### src/pay.rs"), "{pack}");
    assert!(!code.contains("src/report.rs"), "{pack}");
    assert_eq!(out["files"][0], "src/pay.rs", "{out}");

    // int-a9tm84#ac2: the intent, what it links to and the task's assumption.
    let ids: Vec<&str> = out["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for want in [&int, &dec, &asm] {
        assert!(ids.contains(&want.as_str()), "{want} not in {ids:?}");
    }
    let related = section(pack, "Related records");
    assert!(related.contains(&format!("### {int} ")), "{pack}");
    assert!(related.contains(&format!("### {dec} ")), "{pack}");

    // int-a9tm84#ac5: tokens is the estimate of what is returned, in budget.
    let tokens = out["tokens"].as_u64().unwrap() as usize;
    assert_eq!(tokens, (pack.len() * 2).div_ceil(7), "{out}");
    assert!(tokens <= out["budget"].as_u64().unwrap() as usize, "{out}");
    let fast = r.pack(&tsk, "fast");
    let t = fast["tokens"].as_u64().unwrap();
    assert!(t <= 4000, "{fast}");
    assert!(
        section(fast["pack"].as_str().unwrap(), "Task").contains(&tsk),
        "{fast}"
    );
}

#[test]
fn an_unknown_task_id_is_refused() {
    let r = Repo::new("unknown");
    // int-a9tm84#ac3: not packed as free text.
    let o = r.run(&["pack", "tsk-zzzzzz", "--json"], "");
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("unknown task tsk-zzzzzz"),
        "{o:?}"
    );
    // A task id is tsk- and six characters; longer text stays text.
    let out = r.pack("tsk-zzzzzz-and-more", "fast");
    assert!(
        out["pack"]
            .as_str()
            .unwrap()
            .contains("tsk-zzzzzz-and-more")
    );
}

#[test]
fn an_amended_task_gets_a_new_pack() {
    let r = Repo::new("amend");
    let (_, _, _, tsk, slice) = planned(&r);
    let first = r.pack(&tsk, "balanced");
    assert_eq!(r.pack(&tsk, "balanced")["cached"], true);
    // int-a9tm84#ac4: the plan changes in run state, which no sync sees.
    r.plan(json!({"slice": slice, "amend": true, "tasks": [
        {"id": tsk, "goal": "Charge one percent and log it", "files": ["src/pay.rs", "src/audit.rs"]}
    ]}));
    let out = r.pack(&tsk, "balanced");
    assert_ne!(out["cached"], true, "{out}");
    let pack = out["pack"].as_str().unwrap();
    assert!(
        section(pack, "Task").contains("Charge one percent and log it"),
        "{pack}"
    );
    assert!(
        section(pack, "Code in scope").contains("### src/audit.rs"),
        "{pack}"
    );
    assert_ne!(first["pack"], out["pack"]);
}

#[test]
fn a_restated_intent_is_followed() {
    let r = Repo::new("restated");
    let (int, _, _, tsk, _) = planned(&r);
    let now = r.record(
        &["intent", "--supersedes", &int, "--state", "in-progress"],
        "",
    );
    let out = r.pack(&tsk, "balanced");
    let task = section(out["pack"].as_str().unwrap(), "Task");
    // int-a9tm84#ac1, int-a9tm84#ac2: the intent as it reads now.
    assert!(
        task.contains(&format!("intent: {now} Charge a fee on transfers")),
        "{task}"
    );
    assert!(task.contains(&format!("{now}#ac1: a transfer")), "{task}");
    assert!(
        out["ids"].as_array().unwrap().iter().any(|v| v == &now),
        "{out}"
    );
}
