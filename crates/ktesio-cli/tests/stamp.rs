//! The install stamp: written once per packaged-file hash, never over a
//! newer ktb, and only by an init that covers the whole repo.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const STAMP: &str = ".ktesio/installed";
const SKILL: &str = ".agents/skills/ktb-help/SKILL.md";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-stamp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Repo { dir }
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn put(&self, rel: &str, text: &str) {
        std::fs::write(self.root().join(rel), text).unwrap();
    }
    fn ktb(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        // Only the test binary's folder and the system dirs: no host CLI, and
        // an empty apps folder, so no GUI app of this machine is seen.
        let path = format!(
            "{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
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
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.ktb(args);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The state of the stamp step in an init reply.
    fn stamp_state(out: &Value) -> String {
        out["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["path"] == STAMP)
            .map(|s| s["state"].as_str().unwrap().to_string())
            .unwrap_or_default()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn hash_of(stamp: &str) -> &str {
    stamp.trim().split_once(' ').unwrap().1
}

/// int-q33ghc#ac1: init writes `<version> <hash>` once and leaves it alone
/// while it holds (an older version with the same hash: stamp_version.rs).
#[test]
fn stamp_is_written_once() {
    let r = Repo::new("once");
    let out = r.ok(&["init", "--host", "claude", "--json"]);
    assert_eq!(Repo::stamp_state(&out), "created");
    let stamp = r.read(STAMP);
    let (v, h) = stamp.trim().split_once(' ').unwrap();
    assert_eq!(v, env!("CARGO_PKG_VERSION"));
    assert_eq!(h.len(), 8);
    assert!(h.bytes().all(|b| b.is_ascii_hexdigit()), "{h}");

    let out = r.ok(&["init", "--host", "claude", "--json"]);
    assert_eq!(Repo::stamp_state(&out), "unchanged");
}

/// int-q33ghc#ac1: another hash, or no file, is rewritten to the current stamp.
#[test]
fn stamp_with_another_hash_is_rewritten() {
    let r = Repo::new("rewrite");
    r.ok(&["init", "--host", "claude", "--json"]);
    let want = r.read(STAMP);

    r.put(STAMP, "0.0.1 00000000\n");
    let out = r.ok(&["init", "--host", "claude", "--json"]);
    assert_eq!(Repo::stamp_state(&out), "updated");
    assert_eq!(r.read(STAMP), want);

    std::fs::remove_file(r.root().join(STAMP)).unwrap();
    let out = r.ok(&["init", "--host", "claude", "--json"]);
    assert_eq!(Repo::stamp_state(&out), "created");
    assert_eq!(r.read(STAMP), want);
}

/// int-q33ghc#ac4: a stamp from a newer ktb stops init before it writes
/// anything, so an old binary never downgrades the skills.
#[test]
fn stamp_from_a_newer_ktb_stops_init() {
    let r = Repo::new("newer");
    r.ok(&["init", "--host", "claude", "--json"]);
    r.put(SKILL, "edited\n");
    r.put(STAMP, "99.0.0 00000000\n");

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec!["init", "--host", "claude", "--json"];
        args.extend_from_slice(extra);
        let o = r.ktb(&args);
        assert_eq!(o.status.code(), Some(3), "{args:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("ktb update"), "{err}");
        assert!(err.contains("99.0.0"), "{err}");
        assert_eq!(r.read(SKILL), "edited\n");
        assert_eq!(r.read(STAMP), "99.0.0 00000000\n");
    }
}

/// int-q33ghc#ac4, int-pe56xj#ac2: a partial init leaves the stamp while a
/// host it left out is behind; a full one (auto covers what ktesio.toml
/// lists) rewrites it.
#[test]
fn stamp_waits_for_the_whole_repo() {
    let r = Repo::new("hosts");
    r.ok(&["init", "--host", "claude,codex", "--json"]);
    let want = r.read(STAMP);
    assert_eq!(hash_of(&want).len(), 8);

    let old = "0.0.1 00000000\n";
    r.put(STAMP, old);
    r.put(".claude/agents/ktb-fast.md", "old\n");
    r.ok(&["init", "--host", "codex", "--json"]);
    assert_eq!(r.read(STAMP), old);

    let out = r.ok(&["init", "--json"]);
    let hosts: Vec<&str> = out["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["host"].as_str().unwrap())
        .collect();
    assert_eq!(hosts, ["claude", "codex"]);
    assert_eq!(r.read(STAMP), want);
}

fn installed_row(r: &Repo) -> Value {
    let d = r.ktb(&["doctor", "--json"]);
    let v: Value = serde_json::from_slice(&d.stdout).unwrap();
    v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "installed files")
        .cloned()
        .expect("installed files row")
}

fn skills_of(r: &Repo) -> Option<String> {
    r.ok(&["status", "--json"])["skills"]
        .as_str()
        .map(str::to_string)
}

/// int-q33ghc#ac3: status and doctor name a stale stamp and its fix.
#[test]
fn stale_stamp_shows_in_status_and_doctor() {
    let r = Repo::new("stale-show");
    r.ok(&["init", "--host", "claude", "--json"]);
    assert_eq!(r.ok(&["status", "--json"]).get("skills"), None);
    assert_eq!(installed_row(&r)["state"], "yes");

    r.put(STAMP, "0.0.1 00000000\n");
    let n = skills_of(&r).expect("skills");
    assert!(n.contains("0.0.1") && n.contains("ktb init"), "{n}");
    let row = installed_row(&r);
    assert_eq!(row["state"], "partial");
    assert!(row["fallback"].as_str().unwrap().contains("ktb init"));

    r.put(STAMP, "99.0.0 00000000\n");
    let n = skills_of(&r).expect("skills");
    assert!(n.contains("99.0.0") && n.contains("ktb update"), "{n}");
    let row = installed_row(&r);
    assert_eq!(row["state"], "partial");
    assert!(row["fallback"].as_str().unwrap().contains("ktb update"));

    std::fs::remove_file(r.root().join(STAMP)).unwrap();
    let n = skills_of(&r).expect("skills");
    assert!(n.contains("ktb init"), "{n}");
    assert_eq!(installed_row(&r)["state"], "partial");
}

/// int-btbjgc#ac1, int-btbjgc#ac2, int-btbjgc#ac3: with a stale stamp,
/// status points at the dry run, doctor names the files `ktb init` would
/// change, and init then changes exactly those.
#[test]
fn stale_stamp_says_what_init_would_change() {
    let r = Repo::new("stale-what");
    // AGENTS.md makes Codex a detected host, so it is installed up front.
    r.ok(&["init", "--host", "claude,codex", "--json"]);
    r.put(STAMP, "0.0.1 00000000\n");
    let n = skills_of(&r).expect("skills");
    assert!(
        n.ends_with("Run `ktb init` (`ktb init --dry-run` lists what it changes)."),
        "{n}"
    );
    let how = |r: &Repo| installed_row(r)["how"].as_str().unwrap().to_string();
    assert_eq!(
        how(&r),
        format!("from ktb 0.0.1; this is ktb {}", env!("CARGO_PKG_VERSION")),
        "only the stamp is behind"
    );

    r.put(".agents/skills/ktb-help/SKILL.md", "old\n");
    assert!(
        how(&r).ends_with("; `ktb init` would change 1 file: .agents/skills/ktb-help/SKILL.md"),
        "{}",
        how(&r)
    );

    for f in ["ktb-fast", "ktb-balanced", "ktb-deep", "ktb-triage"] {
        std::fs::remove_file(r.root().join(format!(".claude/agents/{f}.md"))).unwrap();
    }
    assert!(
        how(&r).ends_with(
            "; `ktb init` would change 5 files: .agents/skills/ktb-help/SKILL.md, .claude/agents/ktb-fast.md, .claude/agents/ktb-balanced.md, .claude/agents/ktb-deep.md and 1 more"
        ),
        "{}",
        how(&r)
    );
    // Asking changed nothing, and init then does what was said.
    assert_eq!(r.read(".agents/skills/ktb-help/SKILL.md"), "old\n");
    let out = r.ok(&["init", "--json"]);
    let changed = out["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| {
            s["path"] != STAMP
                && matches!(s["state"].as_str(), Some("created" | "updated" | "removed"))
        })
        .count();
    assert_eq!(changed, 5, "{out}");

    // Where links can't be made the skill folder is a copy: it changes
    // when its source does, and the dry run says so too.
    let copy = r.root().join(".claude/skills/ktb-help");
    std::fs::remove_file(&copy).unwrap();
    std::fs::create_dir(&copy).unwrap();
    for f in [
        ".agents/skills/ktb-help/SKILL.md",
        ".claude/skills/ktb-help/SKILL.md",
    ] {
        r.put(f, "old\n");
    }
    r.put(STAMP, "0.0.1 00000000\n");
    assert!(
        how(&r).ends_with(
            "; `ktb init` would change 2 files: .agents/skills/ktb-help/SKILL.md, .claude/skills/ktb-help"
        ),
        "{}",
        how(&r)
    );
    let state = |out: &Value, path: &str| {
        out["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["path"] == path)
            .map(|s| s["state"].clone())
    };
    for args in [&["init", "--dry-run", "--json"][..], &["init", "--json"]] {
        let out = r.ok(args);
        assert_eq!(
            state(&out, ".claude/skills/ktb-help"),
            Some("updated".into()),
            "{args:?}: {out}"
        );
    }

    // A stamp from a newer ktb: this ktb can't know what that one writes.
    r.put(STAMP, "99.0.0 00000000\n");
    assert!(!how(&r).contains("would change"), "{}", how(&r));
    let n = skills_of(&r).expect("skills");
    assert!(n.ends_with("Run `ktb update`."), "{n}");
}

/// int-q33ghc#ac3: piped, stderr stays empty and stdout is one JSON value.
#[test]
fn stale_stamp_stays_out_of_pipes() {
    let r = Repo::new("stale-piped");
    r.ok(&["init", "--host", "claude", "--json"]);
    r.put(STAMP, "0.0.1 00000000\n");
    for args in [&["recall", "--json"][..], &["status", "--json"][..]] {
        let o = r.ktb(args);
        assert!(o.status.success(), "{args:?}");
        assert!(o.stderr.is_empty(), "{args:?}: {:?}", o.stderr);
        serde_json::from_slice::<Value>(&o.stdout).unwrap();
    }
}

/// A link a repo ships must not aim init's writes at a file outside it.
#[cfg(unix)]
#[test]
fn stamp_is_not_written_through_a_link_out_of_the_repo() {
    let r = Repo::new("link");
    r.ok(&["init", "--host", "claude", "--json"]);
    let outside = r.dir.join("home/mine.txt");
    std::fs::write(&outside, "mine\n").unwrap();
    let stamp = r.root().join(".ktesio/installed");
    for target in [outside.clone(), r.dir.join("home/not-there.txt")] {
        std::fs::remove_file(&stamp).unwrap();
        std::os::unix::fs::symlink(&target, &stamp).unwrap();
        let out = r.ok(&["init", "--host", "claude", "--json"]);
        assert_eq!(Repo::stamp_state(&out), "skipped", "{out}");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "mine\n");
        assert!(!r.dir.join("home/not-there.txt").exists());
    }
}
