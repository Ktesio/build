//! Citations follow status changes along the chosen supersession path.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ktesio_model::{Kind, Repo, live_intent, status_aliases, status_head, stranded};
use serde_json::{Value, json};

struct Project(PathBuf);

fn id(n: usize) -> String {
    format!("int-{n:06}")
}

impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-history-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let p = Self(dir);
        for sub in ["home", "repo/.ktesio/intents", "repo/tests"] {
            std::fs::create_dir_all(p.0.join(sub)).unwrap();
        }
        p.git(&["init", "-q"]);
        p.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = true\n",
        );
        p.put(".gitignore", ".ktesio/cache/\n");
        p
    }

    fn put(&self, path: &str, text: &str) {
        std::fs::write(self.0.join("repo").join(path), text).unwrap();
    }

    fn intent(&self, n: usize, parents: &[usize], check: &str) {
        let state = if n.is_multiple_of(2) {
            "open"
        } else {
            "in-progress"
        };
        let old: Vec<_> = parents.iter().copied().map(id).collect();
        let key = id(n);
        self.put(&format!(".ktesio/intents/{key}.md"), &format!(
            "+++\nid = \"{key}\"\nkind = \"intent\"\ntitle = \"Export\"\ncreated = \"2026-01-01\"\nsupersedes = {old:?}\ntags = [\"status-{state}\"]\n+++\n\nStatus: {state}\nac1: {check}\n"
        ));
    }

    fn records(&self) -> Vec<ktesio_model::Record> {
        let (records, invalid) = Repo::new(self.0.join("repo"))
            .load(&[Kind::Intent])
            .unwrap();
        assert!(invalid.is_empty(), "{invalid:?}");
        records
    }

    fn command(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir(self.0.join("repo"))
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)));
        c
    }

    fn git(&self, args: &[&str]) {
        let o = self
            .command("git")
            .args([
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }

    fn ktb(&self, args: &[&str], input: &str) -> Value {
        let mut c = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .env("GIT_TRACE2_EVENT", self.0.join("trace"))
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let o = c.wait_with_output().unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn plan_original(&self) -> String {
        self.intent(0, &[], "writes CSV");
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "start"]);
        let plan = json!({"intent": id(0), "tasks": [
            {"goal": "Test export", "files": ["tests/export.sh"], "check": "sh tests/export.sh", "acs": ["ac1"]}
        ]});
        let reply = self.ktb(&["plan"], &plan.to_string());
        reply["tasks"][0]["id"].as_str().unwrap().to_string()
    }

    fn cite_original(&self) {
        self.put(
            "tests/export.sh",
            "# int-000000#ac1\ntest -f tests/export.sh\n",
        );
        self.git(&["add", "-A"]);
    }

    fn stale(&self) -> bool {
        let check = self.ktb(&["check", "--all"], "");
        check["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "stale-citation")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// int-ch1f2a#ac1: plan before any moves, then cite only the original id.
#[test]
fn the_original_test_still_counts() {
    for moves in [15, 16, 17, 100] {
        let p = Project::new(&format!("moves-{moves}"));
        let task = p.plan_original();
        for n in 1..=moves {
            p.intent(n, &[n - 1], "writes CSV");
        }
        p.cite_original();
        p.ktb(&["sync"], "");
        let head = id(moves);
        let pack = p.ktb(&["pack", &task], "");
        assert!(
            pack["pack"]
                .as_str()
                .unwrap()
                .contains(&format!("- {head}#ac1: writes CSV")),
            "{pack}"
        );
        assert!(!p.stale(), "{moves} moves");
        let status = p.ktb(&["status", "--left"], "");
        assert_eq!(status["left"]["done"], 0, "{moves} moves: {status}");
        assert_eq!(status["left"]["intents"][0]["uncommitted"], json!(["ac1"]));
        let verify = p.ktb(&["verify", &task], "");
        assert_eq!(verify["pass"], true, "{verify}");
        assert_eq!(verify["slice_intent"]["to"], head, "{verify}");
        p.git(&["commit", "-qm", "test export"]);
        let status = p.ktb(&["status", "--left"], "");
        assert_eq!(status["left"]["done"], 1, "{moves} moves: {status}");
    }
}

/// int-ch1f2a#ac2: restoring the words cannot restore the evidence.
#[test]
fn a_rewrite_strands_the_original_slice() {
    let p = Project::new("rewrite");
    let task = p.plan_original();
    p.intent(1, &[0], "writes JSON");
    p.intent(2, &[1], "writes CSV");
    p.intent(3, &[2], "writes CSV");
    let records = p.records();
    assert_eq!(live_intent(&records, &id(0)), id(3));
    assert_eq!(status_head(&records, &id(0)), id(0));
    assert_eq!(stranded(&records, &id(0)), Some(id(3).as_str()));
    assert_eq!(status_aliases(&records, &id(3)), [id(3), id(2)]);
    p.cite_original();
    assert!(p.stale());
    let status = p.ktb(&["status", "--left"], "");
    assert_eq!(status["left"]["done"], 0, "{status}");
    assert_eq!(status["left"]["slice"]["stranded"], true, "{status}");
    assert_eq!(status["left"]["slice"]["live"], id(3), "{status}");
    let verify = p.ktb(&["verify", &task], "");
    assert_eq!(verify["pass"], true, "{verify}");
    assert!(verify.get("slice_intent").is_none(), "{verify}");
}

/// int-ch1f2a#ac2: a second branch cannot borrow the winner's citations.
#[test]
fn only_the_newer_branch_inherits() {
    let p = Project::new("fork");
    p.intent(0, &[], "writes CSV");
    p.intent(1, &[0], "writes CSV");
    p.intent(2, &[0], "writes CSV");
    let records = p.records();
    assert_eq!(status_head(&records, &id(0)), id(2));
    assert_eq!(status_aliases(&records, &id(2)), [id(2), id(0)]);
    assert_eq!(status_aliases(&records, &id(1)), [id(1)]);
    p.cite_original();
    let status = p.ktb(&["status", "--left"], "");
    assert_eq!(status["left"]["done"], 1, "{status}");
    assert_eq!(status["left"]["intents"][0]["id"], id(1), "{status}");
}

/// int-ch1f2a#ac2: a merge cannot bypass a rewrite on the chosen branch.
#[test]
fn a_matching_detour_does_not_clear_a_stale_citation() {
    let p = Project::new("merge");
    p.intent(0, &[], "writes CSV");
    p.intent(1, &[0], "writes CSV");
    p.intent(2, &[0], "writes JSON");
    p.intent(3, &[1, 2], "writes CSV");
    p.cite_original();
    assert!(p.stale());
    let records = p.records();
    assert_eq!(status_aliases(&records, &id(3)), [id(3), id(1)]);
    assert_eq!(status_head(&records, &id(0)), id(0));
}

/// int-ch1f2a#ac2: no live head means no other id can supply evidence.
#[test]
fn a_cycle_has_no_aliases() {
    let p = Project::new("cycle");
    p.intent(0, &[2], "writes CSV");
    p.intent(1, &[0], "writes CSV");
    p.intent(2, &[1], "writes CSV");
    let records = p.records();
    for n in 0..3 {
        assert_eq!(status_head(&records, &id(n)), id(n));
        assert_eq!(status_aliases(&records, &id(n)), [id(n)]);
    }
}

/// int-ch1f2a#ac1: the only proof predates every live intent.
#[test]
fn a_status_move_keeps_yesterdays_docs_trailers() {
    let p = Project::new("dated");
    p.intent(0, &[], "writes CSV");
    p.git(&["add", "-A"]);
    let created = p
        .command("git")
        .env("GIT_AUTHOR_DATE", "2026-01-01T12:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T12:00:00Z")
        .args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "docs: describe export\n\nKtesio-Intent: int-000000\nKtesio-Checks: int-000000#ac1",
        ])
        .output()
        .unwrap();
    assert!(created.status.success(), "{created:?}");
    p.intent(1, &[0], "writes CSV");
    let file = ".ktesio/intents/int-000001.md";
    let moved = std::fs::read_to_string(p.0.join("repo").join(file)).unwrap();
    p.put(file, &moved.replace("2026-01-01", "2026-01-02"));
    p.git(&["add", "-A"]);
    let status = p.ktb(&["status", "--left"], "");
    assert_eq!(status["left"]["done"], 1, "{status}");
}

/// int-ch1f2a#ac1: 400 aliases times five criteria exceed a Windows command line.
#[test]
fn many_aliases_and_checks_keep_git_arguments_short() {
    let p = Project::new("many-criteria");
    let checks = "writes CSV\nac2: header\nac3: body\nac4: escaping\nac5: encoding";
    p.intent(0, &[], checks);
    for n in 1..400 {
        p.intent(n, &[n - 1], checks);
    }
    p.git(&["add", "-A"]);
    p.git(&["commit", "-qm", "start"]);
    let plan = json!({"intent": id(399), "tasks": [
        {"goal": "Test CSV", "files": ["tests/export.sh"], "check": "sh tests/export.sh",
         "acs": ["ac1", "ac2", "ac3", "ac4", "ac5"]}
    ]});
    let reply = p.ktb(&["plan"], &plan.to_string());
    let task = reply["tasks"][0]["id"].as_str().unwrap();
    p.put(
        "tests/export.sh",
        "# int-000000#ac1 int-000000#ac2 int-000000#ac3 int-000000#ac4 int-000000#ac5\nexit 0\n",
    );
    p.git(&["add", "-A"]);
    let result = p.ktb(&["verify", task], "");
    assert_eq!(result["pass"], true, "{result}");
    let trace = std::fs::read_to_string(p.0.join("trace")).unwrap();
    let mut found = false;
    for event in trace
        .lines()
        .filter_map(|s| serde_json::from_str::<Value>(s).ok())
    {
        if let Some(argv) = event["argv"].as_array()
            && argv.iter().any(|a| a == "grep")
            && argv.iter().any(|a| a == "--untracked")
        {
            found = true;
            let len: usize = argv
                .iter()
                .map(|a| a.as_str().unwrap().encode_utf16().count() + 1)
                .sum();
            assert!(
                len < 32_767,
                "git grep would require at least {len} characters"
            );
        }
    }
    assert!(found, "missing citation search in Git trace");
}
