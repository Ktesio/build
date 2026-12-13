//! int-qn0s8w#ac9: `status --json` lists each `[[status]]` with its `on`,
//! `count` and `built`, and a ktb-moved intent carries `moved` under
//! `--left`; `digest` shows the Statuses table with a "Moved in" column and
//! a Moves table. A repo without `[[status]]` shows neither.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const STATUSES: &str = r#"
[[status]]
name = "ready"
on = { committed = "in-progress" }
[[status]]
name = "in-progress"
active = true
[[status]]
name = "done"
done = true
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, toml: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-moves-show-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", &format!("[index]\nmodel = \"off\"\n{toml}"));
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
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
        assert!(o.status.success(), "git {args:?}");
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "--short=7", "HEAD"])
            .trim()
            .to_string()
    }
    /// An intent record: its status tag, any supersedes, a `Moved:` body
    /// line and the mark a ktb move carries.
    fn intent(&self, id: &str, status: &str, supersedes: &str, moved: Option<&str>) {
        let sup = if supersedes.is_empty() {
            String::new()
        } else {
            format!("supersedes = [\"{supersedes}\"]\n")
        };
        let mark = if moved.is_some() {
            ", \"moved-by-ktb\""
        } else {
            ""
        };
        let line = moved.map(|m| format!("\n{m}\n")).unwrap_or_default();
        let tags = if status.is_empty() {
            String::new()
        } else {
            format!("tags = [\"status-{status}\"{mark}]\n")
        };
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"Work {id}\"\ncreated = \"2026-12-01\"\n{tags}{sup}+++\n\nWhy.\n{line}"
            ),
        );
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let mut a = args.to_vec();
        a.push("--json");
        let o = self.run(&a);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn text(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Three commits: two intents start in `ready`; the first moves to
/// `in-progress` by ktb (its record names the `committed` event), the
/// second by a person (`--state`, no mark).
fn moved_repo(name: &str) -> (Repo, String) {
    let r = Repo::new(name, STATUSES);
    r.intent("int-aaaaaa", "ready", "", None);
    r.intent("int-cccccc", "ready", "", None);
    r.commit("start");
    r.intent(
        "int-bbbbbb",
        "in-progress",
        "int-aaaaaa",
        Some("Moved: ready -> in-progress on committed"),
    );
    let moved_sha = r.commit("ktb moves a");
    r.intent("int-dddddd", "in-progress", "int-cccccc", None);
    r.commit("person moves c");
    (r, moved_sha)
}

fn statuses_entry<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["statuses"]["list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no status {name}"))
}

#[test]
fn status_json_lists_on_count_and_moved() {
    let (r, moved_sha) = moved_repo("json");

    let v = r.json(&["status"]);
    let ready = statuses_entry(&v, "ready");
    assert_eq!(ready["on"]["committed"], "in-progress");
    assert!(statuses_entry(&v, "in-progress").get("on").is_none());
    assert_eq!(statuses_entry(&v, "in-progress")["count"], 2);

    let left = r.json(&["status", "--left"]);
    let intents = left["left"]["intents"].as_array().unwrap();
    let moved = intents
        .iter()
        .find(|i| i["id"] == "int-bbbbbb")
        .expect("moved intent listed");
    assert_eq!(moved["status"], "in-progress");
    assert_eq!(moved["moved"]["from"], "ready");
    assert_eq!(moved["moved"]["event"], "committed");
    assert_eq!(moved["moved"]["commit"], moved_sha);
    let person = intents
        .iter()
        .find(|i| i["id"] == "int-dddddd")
        .expect("person-moved intent listed");
    assert!(person.get("moved").is_none());
}

#[test]
fn digest_shows_statuses_moves_and_moved_in() {
    let (r, moved_sha) = moved_repo("digest");

    let text = r.text(&["digest", "--since", "0"]);
    assert!(text.contains("Moved in"), "{text}");
    assert!(text.contains("**Moves**"), "{text}");
    assert!(text.contains("From -> To"), "{text}");
    assert!(text.contains(&moved_sha), "{text}");
    let ktb_row = text
        .lines()
        .find(|l| l.contains("int-bbbbbb"))
        .expect("ktb move row");
    assert!(ktb_row.contains("ktb"), "{ktb_row}");
    let person_row = text
        .lines()
        .find(|l| l.contains("int-dddddd"))
        .expect("person move row");
    assert!(person_row.contains("person"), "{person_row}");

    let json = r.json(&["digest", "--since", "0"]);
    let moves = json["moves"].as_array().unwrap();
    assert_eq!(moves.len(), 2);
    assert!(
        moves
            .iter()
            .any(|m| m["by"] == "ktb" && m["event"] == "committed")
    );
    assert!(moves.iter().any(|m| m["by"] == "person"));
}

#[test]
fn no_status_table_no_moves_table() {
    let r = Repo::new("plain", "");
    r.intent("int-aaaaaa", "", "", None);
    r.commit("start");

    let v = r.json(&["status"]);
    assert!(v.get("statuses").is_none());
    let text = r.text(&["digest", "--since", "0"]);
    assert!(!text.contains("Moved in"), "{text}");
    assert!(!text.contains("**Moves**"), "{text}");
}
