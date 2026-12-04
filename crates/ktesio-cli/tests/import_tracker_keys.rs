//! End-to-end: a story file matches its tracker key when BMAD cut the key.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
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
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";
const STORY: &str = "## Acceptance Criteria\n\n- the page works\n";

/// int-v6tc5t: BMAD cuts sprint-status.yaml keys at 64 characters; a
/// story file whose name starts with a key of its `N-M-` number matches
/// it, so it is in neither list and takes the key's status.
#[test]
fn a_cut_tracker_key_matches_its_story_file() {
    let r = Repo::new("import-tracker-keys");
    let long = "1-1-restructure-the-workspace-into-five-crates-without-breaking-the-cli";
    let cut = &long[..64];
    let long3 = "1-3-reset-a-forgotten-password-by-email-with-a-link-that-expires-soon";
    let cut3 = &long3[..64];
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        &format!(
            "development_status:\n  {cut}: done\n  1-2-logout: review\n  1-3-reset: backlog\n  {cut3}: ready-for-dev\n  1-4-the-user-s-export: done\n  1-5-csv-export-of-every-row: done\n  1-6-pdf-export: done\n"
        ),
    );
    // 1-4's slug is spelled another way in its file name.
    for n in [long, "1-2-logout", long3, "1-4-the-users-export"] {
        r.put(&format!("{IA}/{n}.md"), &format!("# Story {n}\n\n{STORY}"));
    }
    // Quick-flow specs: 1-5's under a shorter slug; one beside 1-6 is a
    // follow-up, not 1-6's spec.
    r.put(
        &format!("{IA}/spec-1-5-csv-export.md"),
        &format!("# CSV\n\n{STORY}"),
    );
    r.put(
        &format!("{IA}/spec-1-6-round1-fixes.md"),
        &format!("# Fixes\n\n{STORY}"),
    );
    // Reviews beside story 1-2 are not that story, even one named after it
    // or one that reads like a story.
    r.put(&format!("{IA}/1-2-review-findings.md"), "Two findings.\n");
    r.put(
        &format!("{IA}/1-2-logout-code-review.md"),
        "Two findings.\n",
    );
    r.put(
        &format!("{IA}/1-2-sign-out-draft.md"),
        &format!("# Story 1.2 draft\n\n{STORY}"),
    );
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    let t = &out["tracker"];
    // int-v6tc5t#ac1: the cut key and its file match.
    assert_eq!(
        t["files_without_key"],
        serde_json::json!([format!("{IA}/1-2-sign-out-draft.md")]),
        "{out}"
    );
    assert_eq!(t["matched"], 5, "{out}");
    assert_eq!(
        out["skipped"],
        serde_json::json!([
            format!("{IA}/1-2-logout-code-review.md"),
            format!("{IA}/1-2-review-findings.md")
        ]),
        "{out}"
    );
    // int-v6tc5t#ac3: of two keys numbered 1-3 that start the file's name,
    // the one BMAD cut is its key; companions take none.
    assert_eq!(
        t["keys_without_file"],
        serde_json::json!(["1-3-reset", "1-6-pdf-export"]),
        "{out}"
    );
    // int-v6tc5t#ac2: each file takes its key's status.
    let tags = |stem: &str| -> String {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["source"].as_str().unwrap().contains(stem))
            .unwrap_or_else(|| panic!("no {stem}: {out}"));
        let body = std::fs::read_to_string(
            r.root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap())),
        )
        .unwrap();
        body.lines()
            .find(|l| l.starts_with("tags"))
            .unwrap()
            .to_string()
    };
    assert!(tags(long).contains("status-done"), "{}", tags(long));
    assert!(tags(long3).contains("status-open"), "{}", tags(long3));
    assert!(tags("1-2-logout").contains("status-in-progress"));
    assert!(tags("1-4-the-users").contains("status-done"));
    assert!(
        tags("spec-1-5").contains("status-done"),
        "{}",
        tags("spec-1-5")
    );
    assert!(
        !tags("spec-1-6").contains("status-"),
        "{}",
        tags("spec-1-6")
    );
}
