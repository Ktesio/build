//! End-to-end: `status` honours an intent's done, on-hold and in-progress
//! status, imported from a tracker or stated with `ktb record --state`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
        Sandbox { dir }
    }
    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin, &[]);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

const STORY: &str = "## Acceptance Criteria\n\n- AC1: the page works\n- AC2: the page logs\n";

/// A BMAD repo whose tracker gives each story a status.
fn bmad(name: &str, stories: &[(&str, &str)]) -> Sandbox {
    let s = Sandbox::new(name);
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    let ia = "_bmad-output/implementation-artifacts";
    let mut tracker = String::from("development_status:\n");
    for (key, status) in stories {
        put(
            &r,
            &format!("{ia}/{key}.md"),
            &format!("# Story {key}\n\n{STORY}"),
        );
        tracker.push_str(&format!("  {key}: {status}\n"));
    }
    put(&r, &format!("{ia}/sprint-status.yaml"), &tracker);
    s.json(&["import", "--from", "bmad", "--no-statuses", "--json"], "");
    s
}

fn left(s: &Sandbox) -> Value {
    s.json(&["status", "--left", "--json"], "")
}

/// (title, state) of each unfinished intent, in the order `left` lists them.
fn states(v: &Value) -> Vec<(String, String)> {
    v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["title"].as_str().unwrap().to_string(),
                i["state"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn id_of(v: &Value, title: &str) -> String {
    v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == title)
        .unwrap_or_else(|| panic!("no {title} in {v}"))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// int-3p1qdh: what the tracker said is what `status` says.
#[test]
fn imported_done_and_on_hold_are_not_next() {
    let s = bmad(
        "held-import",
        &[
            ("1-1-login", "done"),
            ("1-2-logout", "on-hold"),
            ("1-3-reset", "backlog"),
            ("1-4-invite", "in-progress"),
        ],
    );
    let v = left(&s);
    // int-3p1qdh#ac1: the shipped story is done, not left.
    assert_eq!(v["left"]["done"], 1, "{v}");
    // int-3p1qdh#ac2, int-3p1qdh#ac4: the held one is listed last as held, and counted.
    assert_eq!(v["left"]["held"], 1, "{v}");
    // The two buildable ones come in id order (same day), the held one last.
    let mut got = states(&v);
    assert_eq!(
        got.pop().unwrap(),
        ("1-2-logout".to_string(), "held".to_string()),
        "{v}"
    );
    got.sort();
    assert_eq!(
        got,
        [
            ("1-3-reset".to_string(), "todo".to_string()),
            ("1-4-invite".to_string(), "doing".to_string()),
        ],
        "{v}"
    );
    let held = s.json(
        &["recall", &id_of(&v, "1-2-logout"), "--full", "--json"],
        "",
    );
    assert!(
        held["records"][0]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "status-on-hold"),
        "{held}"
    );
    // int-3p1qdh#ac7: the story in progress is next, before the older todo.
    let cmd = v["next"]["cmd"].as_str().unwrap();
    assert!(cmd.ends_with(&id_of(&v, "1-4-invite")), "{v}");
    assert!(
        v["next"]["why"].as_str().unwrap().contains("1 on hold"),
        "{v}"
    );
}

/// int-3p1qdh#ac3: a store of held and shipped stories has nothing to build.
#[test]
fn only_held_work_is_not_built() {
    let s = bmad(
        "held-only",
        &[
            ("1-1-a", "on-hold"),
            ("1-2-b", "blocked"),
            ("1-3-c", "paused"),
            ("1-4-d", "done"),
        ],
    );
    let v = left(&s);
    let action = v["next"]["action"].as_str().unwrap();
    assert!(
        !action.starts_with("build") && !action.starts_with("untangle"),
        "{v}"
    );
    let why = v["next"]["why"].as_str().unwrap();
    assert!(
        why.contains("1 of 4 intents done") && why.contains("3 on hold"),
        "{v}"
    );
    assert_eq!(
        (&v["left"]["done"], &v["left"]["held"]),
        (&Value::from(1), &Value::from(3))
    );
}

/// int-3p1qdh#ac5, int-3p1qdh#ac6: `--state` restates an intent, and its goal follows.
#[test]
fn restating_sets_a_state_and_the_goal_keeps_its_part() {
    let s = Sandbox::new("held-restate");
    s.json(&["init", "--host", "claude", "--json"], "");
    let rec = |args: &[&str], body: &str| -> String {
        let mut a = vec!["record", "intent"];
        a.extend(args);
        a.push("--json");
        s.json(&a, body)["id"].as_str().unwrap().to_string()
    };
    let a = rec(
        &[
            "--title", "Part A", "--path", "src/a.rs", "--tag", "money", "--ref", "LIN-7",
        ],
        "Why A.\nac1: a works\n",
    );
    let b = rec(&["--title", "Part B"], "ac1: b works\n");
    let goal = rec(
        &[
            "--title",
            "The goal",
            "--link",
            &format!("depends_on:{a}"),
            "--link",
            &format!("depends_on:{b}"),
        ],
        "Both parts.\n",
    );
    let v = left(&s);
    assert!(v["next"]["cmd"].as_str().unwrap().ends_with(&a), "{v}");

    // On hold: the same intent, one tag different.
    let held = rec(&["--supersedes", &a, "--state", "on-hold"], "");
    let text =
        std::fs::read_to_string(s.repo().join(format!(".ktesio/intents/{held}.md"))).unwrap();
    for want in [
        "title = \"Part A\"",
        "paths = [\"src/a.rs\"]",
        "tags = [\"money\", \"status-on-hold\"]",
        "ref = \"LIN-7\"",
        "Why A.\nac1: a works",
    ] {
        assert!(text.contains(want), "no {want} in {text}");
    }
    let v = left(&s);
    assert!(v["next"]["cmd"].as_str().unwrap().ends_with(&b), "{v}");
    // The goal still waits on the part, under its new id.
    let g = v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == goal.as_str())
        .unwrap();
    assert_eq!(g["parts"], "0/2", "{v}");
    assert!(
        g["waits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w == held.as_str()),
        "{v}"
    );

    // B done: nothing is ready, and nothing is stuck either.
    rec(&["--supersedes", &b, "--state", "done"], "");
    let v = left(&s);
    let action = v["next"]["action"].as_str().unwrap();
    assert!(
        !action.starts_with("build") && !action.starts_with("untangle"),
        "{v}"
    );
    assert!(
        v["next"]["why"]
            .as_str()
            .unwrap()
            .contains("1 on hold, 1 waiting on them"),
        "{v}"
    );

    // Off hold again, then done: the goal's parts are done, so it is.
    let open = rec(&["--supersedes", &held, "--state", "open"], "");
    let v = left(&s);
    assert!(v["next"]["cmd"].as_str().unwrap().ends_with(&open), "{v}");
    rec(&["--supersedes", &open, "--state", "done"], "");
    let v = left(&s);
    assert_eq!(v["left"]["done"], 3, "{v}");
    assert!(v["left"]["intents"].as_array().unwrap().is_empty(), "{v}");

    // A dropped intent is not restated back to life.
    let gone = rec(&["--title", "Dropped part"], "ac1: x\n");
    s.json(
        &[
            "record",
            "decision",
            "--title",
            "Dropped: the part",
            "--supersedes",
            &gone,
            "--json",
        ],
        "Not needed.\n",
    );
    let o = s.run(
        &["record", "intent", "--supersedes", &gone, "--state", "open"],
        "",
        &[],
    );
    assert_eq!(o.status.code(), Some(2));

    // Only a state, and only an intent. A restated id now resolves to its
    // live intent (int-qn0s8w#ac2), so `a` is no longer refused here.
    for bad in [
        vec![
            "record",
            "intent",
            "--supersedes",
            goal.as_str(),
            "--state",
            "dropped",
        ],
        vec![
            "record",
            "decision",
            "--supersedes",
            goal.as_str(),
            "--state",
            "done",
        ],
    ] {
        assert_eq!(s.run(&bad, "", &[]).status.code(), Some(2), "{bad:?}");
    }
}

/// int-3p1qdh#ac5: a restated intent is the same intent, so what tests
/// cited under its old id still counts; and a goal run with nothing but
/// held parts says so instead of blaming a cycle (int-3p1qdh#ac2).
#[test]
fn restated_intent_keeps_its_cited_checks() {
    let s = Sandbox::new("held-cited");
    let r = s.repo();
    // A real repository, with git on PATH: citations come from tracked files.
    std::fs::remove_dir_all(r.join(".git")).unwrap();
    let path = format!(
        "{}:{}",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(args)
            .current_dir(&r)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "T"]);
    let ktb = |args: &[&str], stdin: &str| -> Value {
        let o = s.run(args, stdin, &[("PATH", &path)]);
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&o.stderr)))
    };
    ktb(&["init", "--host", "claude", "--json"], "");
    // No embedding model: nothing here may fetch one.
    let cfg = std::fs::read_to_string(r.join("ktesio.toml")).unwrap();
    std::fs::write(
        r.join("ktesio.toml"),
        format!("{cfg}\n[index]\nmodel = \"off\"\n"),
    )
    .unwrap();
    let rec = |args: &[&str], body: &str| -> String {
        let mut a = vec!["record", "intent"];
        a.extend(args);
        a.push("--json");
        ktb(&a, body)["id"].as_str().unwrap().to_string()
    };
    let a = rec(&["--title", "Part A"], "ac1: a works\nac2: a logs\n");
    let goal = rec(
        &["--title", "The goal", "--link", &format!("depends_on:{a}")],
        "One part.\n",
    );
    put(&r, "tests/a.rs", &format!("// {a}#ac1\n"));
    git(&["add", "-A"]);
    git(&["commit", "-qm", "init"]);
    let acs = |v: &Value, id: &str| -> (String, String) {
        let i = v["left"]["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .unwrap_or_else(|| panic!("no {id} in {v}"));
        (
            i["state"].as_str().unwrap().to_string(),
            i["acs"].as_str().unwrap().to_string(),
        )
    };
    let v = ktb(&["status", "--left", "--json"], "");
    assert_eq!(acs(&v, &a), ("doing".to_string(), "1/2".to_string()), "{v}");

    let held = rec(&["--supersedes", &a, "--state", "on-hold"], "");
    let v = ktb(&["status", "--left", "--json"], "");
    assert_eq!(
        acs(&v, &held),
        ("held".to_string(), "1/2".to_string()),
        "{v}"
    );
    // The goal's only part is held: a goal run stops and says why.
    let run = ktb(&["run", "--intent", &goal, "--max-usd", "1", "--json"], "");
    assert_eq!(run["pass"], false, "{run}");
    let why = run["stopped"].as_str().unwrap();
    assert!(why.contains("on hold") && !why.contains("cycle"), "{run}");

    let open = rec(&["--supersedes", &held, "--state", "open"], "");
    let v = ktb(&["status", "--left", "--json"], "");
    assert_eq!(
        acs(&v, &open),
        ("doing".to_string(), "1/2".to_string()),
        "{v}"
    );
    // A rewrite is another intent: it starts from nothing.
    let rewritten = rec(
        &["--title", "Part A, rewritten", "--supersedes", &open],
        "ac1: a works differently\nac2: a logs\n",
    );
    let v = ktb(&["status", "--left", "--json"], "");
    assert_eq!(
        acs(&v, &rewritten),
        ("todo".to_string(), "0/2".to_string()),
        "{v}"
    );
}
