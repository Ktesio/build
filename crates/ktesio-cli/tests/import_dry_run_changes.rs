//! End-to-end: a dry run says what each `changed` item changes (links,
//! checks, tags, title, text), in the JSON and the text output, and the
//! import itself reports the same.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio/intents")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
    fn env<'a>(&self, c: &'a mut Command) -> &'a mut Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
    }
    fn json(&self, args: &[&str]) -> Value {
        let o: Output = self
            .env(Command::new(env!("CARGO_BIN_EXE_ktb")).args(args))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb` at a terminal, through `script`: what the person sees.
    #[cfg(unix)]
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{a}'"))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let mut child = self
            .env(&mut c)
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // `script` ends when its input does: keep it open until ktb exits.
        let stdin = child.stdin.take();
        let o = child.wait_with_output().unwrap();
        drop(stdin);
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PA: &str = "_bmad-output/planning-artifacts";
const IA: &str = "_bmad-output/implementation-artifacts";

const EPICS_BEFORE: &str = "# Agents - Epic Breakdown

## Epic 3: Accounts

People keep an account.

### Story 3.1: Sign in

- a person signs in with a link
- the link expires in ten minutes

### Story 3.2: Sign out

- the session ends
";

const EPICS_AFTER: &str = "# Agents - Epic Breakdown

## Epic 3: Accounts

People keep an account, from sign-in to deletion.

### Story 3.1: Sign in

- a person signs in with a link
- the link expires in five minutes

### Story 3.3: Delete the account

- everything is gone
";

fn item<'a>(out: &'a Value, at: &str) -> &'a Value {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains(at))
        .unwrap_or_else(|| panic!("no item from {at}: {out}"))
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}

/// int-0hrp2c#ac1, int-0hrp2c#ac2, int-0hrp2c#ac3
#[test]
fn a_dry_run_says_what_each_rewrite_changes() {
    let r = Repo::new("import-dry-run-changes");
    r.put(&format!("{PA}/epics.md"), EPICS_BEFORE);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  epic-3: backlog\n",
    );
    r.put(
        &format!("{IA}/3-4-export-data.md"),
        "# Story 3.4: Export data\n\n## Acceptance Criteria\n\n1. a zip is offered\n",
    );
    let first = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    let old = |at: &str| item(&first, at)["id"].as_str().unwrap().to_string();
    let (s31, s32) = (old("@Story 3.1"), old("@Story 3.2"));

    r.put(&format!("{PA}/epics.md"), EPICS_AFTER);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  epic-3: in-progress\n",
    );
    let mut acs = String::from("1. a zip is offered\n");
    for n in 2..=8 {
        acs.push_str(&format!("{n}. export check number {n}\n"));
    }
    r.put(
        &format!("{IA}/3-4-export-data.md"),
        &format!("# Story 3.4: Export all data\n\n## Acceptance Criteria\n\n{acs}"),
    );
    r.put(
        ".ktesio/intents/int-hand33.md",
        "+++\nid = \"int-hand33\"\nkind = \"intent\"\ntitle = \"3.3: Delete the account\"\ncreated = \"2026-11-29\"\ntags = [\"bmad\", \"story\"]\n+++\n\nac1: kept\n",
    );

    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    // int-0hrp2c#ac1: links added and removed, a story rewritten under it,
    // its tags, its text.
    let epic = &item(&dry, "@Epic 3:")["changes"];
    assert_eq!(strs(&epic["links_added"]), ["int-hand33"], "{dry}");
    assert_eq!(
        strs(&epic["links_removed"]),
        std::slice::from_ref(&s32),
        "{dry}"
    );
    assert_eq!(strs(&epic["relinked"]), std::slice::from_ref(&s31), "{dry}");
    assert_eq!(strs(&epic["tags_added"]), ["status-in-progress"], "{dry}");
    assert_eq!(strs(&epic["tags_removed"]), ["status-open"], "{dry}");
    assert_eq!(epic["body"], true, "{dry}");
    assert!(epic.get("title").is_none(), "{dry}");
    // int-0hrp2c#ac2: checks added and removed, read without their number
    // or line; its links stay.
    let story = &item(&dry, "@Story 3.1")["changes"];
    assert_eq!(
        strs(&story["checks_added"]),
        ["the link expires in five minutes"],
        "{dry}"
    );
    assert_eq!(
        strs(&story["checks_removed"]),
        ["the link expires in ten minutes"],
        "{dry}"
    );
    assert!(story.get("links_added").is_none(), "{dry}");
    assert!(story.get("title").is_none(), "{dry}");
    // int-0hrp2c#ac3: the title, and a long list cut to five with `more`.
    let file = &item(&dry, "3-4-export-data.md")["changes"];
    assert_eq!(file["title"], true, "{dry}");
    assert_eq!(strs(&file["checks_added"]).len(), 5, "{dry}");
    assert_eq!(file["more"]["checks_added"], 2, "{dry}");
    // Only a changed item says what changes.
    for i in dry["items"].as_array().unwrap() {
        assert_eq!(i["state"] == "changed", i.get("changes").is_some(), "{i}");
    }

    // int-0hrp2c#ac4: the text output gives one line under each.
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--no-statuses", "--dry-run"]);
        for want in [
            format!("links +int-hand33 -{s32}; relinked {s31}"),
            "tags +status-in-progress -status-open; text".to_string(),
            "checks +1 -1".to_string(),
            "checks +7 -0; title; text".to_string(),
        ] {
            assert!(text.contains(&want), "{want}: {text}");
        }
    }

    // The import reports what its dry run did.
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    for at in ["@Epic 3:", "@Story 3.1", "3-4-export-data.md"] {
        assert_eq!(item(&out, at)["changes"], item(&dry, at)["changes"], "{at}");
    }
}

/// int-0hrp2c#ac3, int-8j5aw6#ac4: a document that only shifted says so; with `--only`, a
/// part left out and never written is no link.
#[test]
fn a_shift_is_line_numbers_and_a_part_left_out_is_no_link() {
    let r = Repo::new("import-dry-run-changes-shift");
    let epics = format!("{PA}/epics.md");
    let before = format!("{EPICS_BEFORE}\n### Story 3.4: Export data\n\n- a zip is offered\n");
    r.put(&epics, &before);
    r.put(
        &format!("{IA}/3-4-export-data.md"),
        "# Story 3.4: Export data\n\n## Acceptance Criteria\n\n1. a zip is offered\n",
    );
    r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--only",
        &epics,
        "--json",
    ]);
    r.put(
        &epics,
        &before
            .replace(
                "# Agents - Epic Breakdown\n",
                "# Agents - Epic Breakdown\n\nRead me first.\n",
            )
            .replace("People keep an account.", "People keep their account."),
    );
    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--only",
        &epics,
        "--dry-run",
        "--json",
    ]);
    // int-8j5aw6#ac3, int-8j5aw6#ac4: a story whose lines only moved stays
    // the same, and the reply names its document.
    assert_eq!(item(&dry, "@Story 3.2")["state"], "same", "{dry}");
    assert_eq!(dry["lines_moved"][0], epics.as_str(), "{dry}");
    let epic = &item(&dry, "@Epic 3:")["changes"];
    assert!(
        epic.is_object() && epic.get("links_added").is_none(),
        "{dry}"
    );
    for i in dry["items"].as_array().unwrap() {
        let c = i["changes"].to_string();
        assert!(!c.contains("3-4-export-data"), "{c}");
    }
}
