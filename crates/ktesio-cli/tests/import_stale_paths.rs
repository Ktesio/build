//! Re-import advisories belong to a document and, for sections, its key.

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-stale-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for path in [
            "home",
            "repo/.git",
            "repo/.ktesio/intents",
            "repo/.ktesio/decisions",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        let repo = Self(dir);
        repo.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        repo
    }

    fn put(&self, path: &str, body: &str) {
        let file = self.0.join("repo").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, body).unwrap();
    }

    fn run(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let out = Command::new(bin)
            .current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn import(&self, extra: &[&str]) -> Value {
        let mut args = vec!["import", "--from", "bmad"];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn reimport(&self, extra: &[&str]) -> Value {
        let mut dry = extra.to_vec();
        dry.push("--dry-run");
        let preview = self.import(&dry);
        let written = self.import(extra);
        for key in ["stale", "skipped"] {
            assert_eq!(preview[key], written[key], "{key}: {preview} vs {written}");
        }
        written
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn item<'a>(out: &'a Value, location: &str) -> &'a Value {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().split('#').next() == Some(location))
        .unwrap_or_else(|| panic!("missing {location} in {out}"))
}

const STORY: &str = "# Story 1.2: Sign out\n\n## Acceptance Criteria\n\n- End the session.\n";
const REVIEW: &str = "# Review notes\n\nChecked the session logs.\n";
const OLD: &str = "docs/stories/1-2-logout.md";
const LIVE: &str = "_bmad-output/stories/1-2-logout.md";

/// int-07m5bx#ac1: only the skipped twin's live record needs attention.
#[test]
fn same_name_in_two_story_folders() {
    let r = Repo::new("twins");
    r.put(OLD, STORY);
    r.put(LIVE, STORY);
    r.put("docs/stories/1-3-other.md", "# Story 1.3: Another story\n");
    let first = r.import(&[]);
    let old = &item(&first, OLD)["id"];
    let live = &item(&first, LIVE)["id"];
    assert_ne!(old, live);
    r.put(OLD, REVIEW);

    let all = r.reimport(&[]);
    assert_eq!(all["skipped"], json!([OLD]));
    assert_eq!(all["stale"], json!([old]));
    assert_eq!(&item(&all, LIVE)["id"], live);

    let selected = r.reimport(&["--only", "./_bmad-output//stories/./"]);
    assert!(selected["stale"].is_null(), "{selected}");
    assert!(selected["skipped"].is_null(), "{selected}");
    let other = r.reimport(&["--only", "docs/stories/"]);
    assert_eq!(other["stale"], json!([old]));
    assert_eq!(other["skipped"], json!([OLD]));
}

/// int-07m5bx#ac1: an earlier record can spell the same file differently.
#[test]
fn equivalent_record_path_with_section_and_hash() {
    equivalent_record_path("equivalent", "@Checks~2");
}

/// int-07m5bx#ac1: a skipped whole document still exists at its old path.
#[test]
fn equivalent_record_path_without_section_is_not_a_move() {
    equivalent_record_path("whole", "");
}

fn equivalent_record_path(name: &str, section: &str) {
    let r = Repo::new(name);
    r.put(OLD, REVIEW);
    r.put(LIVE, STORY);
    let prior = r.run(&[
        "record",
        "intent",
        "--title",
        "Previous part",
        "--tag",
        "bmad",
        "--source",
        &format!(r".\docs//stories/./1-2-logout.md{section}#abcd1234"),
    ]);
    let current = r.run(&[
        "record",
        "intent",
        "--title",
        "Restated part",
        "--supersedes",
        prior["id"].as_str().unwrap(),
    ]);
    // Neither taken by an item nor skipped. A basename match alone would flag it.
    r.run(&[
        "record",
        "intent",
        "--title",
        "Archived part",
        "--source",
        "archive/stories/1-2-logout.md@Checks~2#abcd1234",
    ]);
    let out = r.reimport(&[]);
    assert!(item(&out, LIVE)["old"].is_null(), "{out}");
    assert_eq!(out["stale"], json!([current["id"]]), "{out}");
}

/// int-07m5bx#ac1: even paths that resolve back to a selected document
/// must be repo-relative before import looks them up.
#[test]
fn out_of_scope_sources_are_not_stale() {
    let r = Repo::new("outside");
    r.put(OLD, REVIEW);
    r.put("docs/stories/1-3-other.md", "# Story 1.3: Another story\n");
    let absolute = r.0.join("repo").join(OLD);
    for path in [
        absolute.to_str().unwrap(),
        "../repo/docs/stories/1-2-logout.md",
    ] {
        r.run(&["record", "intent", "--title", "Outside", "--source", path]);
    }
    let out = r.reimport(&["--only", "docs"]);
    assert_eq!(out["skipped"], json!([OLD]));
    assert!(out["stale"].is_null(), "{out}");
}

#[cfg(unix)]
fn linked_archive(name: &str) -> Repo {
    let r = Repo::new(name);
    let root = r.0.join("repo");
    r.put(LIVE, STORY);
    fs::create_dir_all(root.join("team/archive")).unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    std::os::unix::fs::symlink("../team/archive", root.join("docs/link")).unwrap();
    r
}

/// int-07m5bx#ac2: a link followed by .. reaches the target's parent.
#[cfg(unix)]
#[test]
fn parent_after_link_keeps_an_existing_story_separate() {
    let r = linked_archive("link-parent");
    r.put("team/stories/1-2-logout.md", STORY);
    let source = "docs/link/../stories/1-2-logout.md";
    assert!(r.0.join("repo").join(source).is_file());
    r.run(&["record", "intent", "--title", "Team", "--source", source]);

    for out in [
        r.import(&["--only", LIVE, "--dry-run"]),
        r.import(&["--only", LIVE]),
    ] {
        assert!(item(&out, LIVE)["old"].is_null(), "{out}");
        assert_eq!(item(&out, LIVE)["state"], "new", "{out}");
    }
}

/// int-07m5bx#ac2: a resolved folder with a missing file still permits a move.
#[cfg(unix)]
#[test]
fn parent_after_link_allows_a_real_move() {
    let r = linked_archive("link-moved");
    fs::create_dir(r.0.join("repo/team/stories")).unwrap();
    r.put(OLD, STORY);
    let old = r.run(&[
        "record",
        "intent",
        "--title",
        "Team",
        "--source",
        "docs/link/../stories/1-2-logout.md",
    ]);
    let out = r.reimport(&["--only", LIVE]);
    assert_eq!(item(&out, LIVE)["old"], old["id"], "{out}");
}

/// int-07m5bx#ac1: discover the skipped story in the real folder and flag its record.
#[cfg(unix)]
#[test]
fn parent_after_link_finds_the_skipped_story() {
    let r = linked_archive("link-skipped");
    let skipped = "team/stories/1-2-logout.md";
    r.put(skipped, REVIEW);
    let old = r.run(&[
        "record",
        "intent",
        "--title",
        "Team",
        "--tag",
        "bmad",
        "--source",
        r"docs\link\..\stories/1-2-logout.md@Checks#abcd1234",
    ]);
    let out = r.reimport(&[]);
    assert_eq!(out["skipped"], json!([skipped]), "{out}");
    assert_eq!(out["stale"], json!([old["id"]]), "{out}");
}

/// int-07m5bx#ac2: a parent step cannot leave the repo and re-enter it.
#[cfg(unix)]
#[test]
fn parent_through_link_cannot_escape_and_return() {
    let r = Repo::new("link-escape");
    r.put(LIVE, STORY);
    let root = r.0.join("repo");
    fs::create_dir(root.join("docs")).unwrap();
    std::os::unix::fs::symlink("..", root.join("docs/link")).unwrap();
    r.run(&[
        "record",
        "intent",
        "--title",
        "Outside",
        "--source",
        "docs/link/../repo/_bmad-output/stories/1-2-logout.md",
    ]);
    let out = r.reimport(&[]);
    assert!(item(&out, LIVE)["old"].is_null(), "{out}");
}

/// int-07m5bx#ac2: a missing or out-of-scope parent cannot supply a move.
#[test]
fn out_of_scope_sources_are_not_moves() {
    for (name, path) in [
        ("escape", r"..\missing/stories/1-2-logout.md"),
        ("missing", "docs/missing/../stories/1-2-logout.md"),
        #[cfg(unix)]
        ("drive", "C:missing/stories/1-2-logout.md"),
        #[cfg(unix)]
        ("unc", r"\\server\share/stories/1-2-logout.md"),
    ] {
        let r = Repo::new(name);
        r.put(LIVE, STORY);
        r.run(&["record", "intent", "--title", "Outside", "--source", path]);
        let out = r.reimport(&[]);
        assert!(item(&out, LIVE)["old"].is_null(), "{path}: {out}");
    }
}

/// int-07m5bx#ac2: a moved story takes its record with it even when a
/// third folder contains a skipped file of the same name.
#[test]
fn only_the_removed_section_is_stale_after_a_move() {
    let r = Repo::new("move");
    let arch = "docs/architecture.md";
    let kept = "# Architecture\n\n## Store\nRows persist.\nWrites are atomic.\n\n## Cache\nKeys expire.\nReads are fast.\n";
    r.put(
        arch,
        &format!("{kept}\n## Queue\nJobs retry.\nDelivery is ordered.\n"),
    );
    r.put(OLD, STORY);
    let first = r.import(&[]);
    let removed = &item(&first, "docs/architecture.md@Queue")["id"];
    let moved = &item(&first, OLD)["id"];

    r.put(arch, kept);
    fs::remove_file(r.0.join("repo").join(OLD)).unwrap();
    r.put(LIVE, STORY);
    r.put(
        "_bmad-output/implementation-artifacts/1-2-logout.md",
        REVIEW,
    );
    let out = r.reimport(&[]);
    assert_eq!(&item(&out, LIVE)["old"], moved);
    assert_eq!(out["stale"], json!([removed]));
    let again = r.reimport(&["--only", LIVE]);
    assert_eq!(item(&again, LIVE)["state"], "same");
    assert!(again["stale"].is_null(), "{again}");
}
