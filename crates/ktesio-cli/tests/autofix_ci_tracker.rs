//! Offline integration tests for Epic 6 (int-76wdsa):
//! - ac1: `ktb check --fix-citations` & `--dry-run` (respecting keep_citations, dated docs, source files)
//! - ac2: `ktb check --format markdown`, `ktb digest --format markdown`, `.github/actions/ktb-check/action.yml`
//! - ac3: `ktb tracker pull|push` offline with fixture transport, preserving human prose and unrelated labels

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktesio-epic6-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn write(&self, rel: &str, body: &str) {
        let p = self.root().join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, body).unwrap();
    }

    fn git(&self, args: &[&str]) {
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
    }

    fn ktb(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c.output().unwrap()
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let o = self.ktb(args);
        let code = o.status.code().unwrap_or(-1);
        let text = String::from_utf8_lossy(&o.stdout);
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!(
                "ktb {args:?} (exit {code}) bad json: {e}\nout: {text}\nerr: {}",
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (code, v)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-76wdsa#ac1: `ktb check --fix-citations` and `--dry-run` atomically
/// update stale superseded record IDs in eligible tracked files while
/// leaving `keep_citations`, dated docs, changelogs, and imported source
/// files untouched.
#[test]
fn fix_citations_rewrites_eligible_files_and_respects_exclusions() {
    let r = Repo::new("fix-citations");
    r.write(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[check]\nkeep_citations = [\"docs/pinned.md\"]\n",
    );
    r.write(
        ".ktesio/decisions/dec-aaa111.md",
        "+++\nid = \"dec-aaa111\"\nkind = \"decision\"\ntitle = \"Old rule\"\nsource = \"specs/imported.md\"\n+++\n\nOld body.\n",
    );
    r.write(
        ".ktesio/decisions/dec-bbb222.md",
        "+++\nid = \"dec-bbb222\"\nkind = \"decision\"\ntitle = \"New rule\"\nsupersedes = [\"dec-aaa111\"]\n+++\n\nNew body.\n",
    );
    r.write(
        "src/lib.rs",
        "// See dec-aaa111 for rules (and dec-aaa111 again, not x-dec-aaa111).\npub fn run() {}\n",
    );
    r.write("docs/pinned.md", "Keep dec-aaa111 here.\n");
    r.write(
        "docs/2026-11-20-notes.md",
        "Dated log mentioning dec-aaa111.\n",
    );
    r.write("CHANGELOG.md", "- Implemented dec-aaa111\n");
    r.write(
        "specs/imported.md",
        "Original spec referencing dec-aaa111.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "init"]);

    // 1. --dry-run previews without mutating disk.
    let (code, dry) = r.json(&["check", "--fix-citations", "--all", "--dry-run", "--json"]);
    assert_eq!(code, 0, "{dry}");
    assert_eq!(dry["dry_run"].as_bool(), Some(true));
    assert_eq!(dry["replacements"].as_u64(), Some(2));
    let files = dry["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{dry}");
    assert_eq!(files[0]["path"].as_str(), Some("src/lib.rs"));
    assert!(
        std::fs::read_to_string(r.root().join("src/lib.rs"))
            .unwrap()
            .contains("dec-aaa111"),
        "dry-run must not modify files"
    );

    // 2. Real run atomically updates eligible file and leaves excluded files untouched.
    let (code, applied) = r.json(&["check", "--fix-citations", "--all", "--json"]);
    assert_eq!(code, 0, "{applied}");
    assert_eq!(applied["dry_run"].as_bool(), Some(false));
    assert_eq!(applied["replacements"].as_u64(), Some(2));

    let src = std::fs::read_to_string(r.root().join("src/lib.rs")).unwrap();
    assert_eq!(
        src,
        "// See dec-bbb222 for rules (and dec-bbb222 again, not x-dec-aaa111).\npub fn run() {}\n"
    );
    assert!(
        std::fs::read_to_string(r.root().join("docs/pinned.md"))
            .unwrap()
            .contains("dec-aaa111")
    );
    assert!(
        std::fs::read_to_string(r.root().join("docs/2026-11-20-notes.md"))
            .unwrap()
            .contains("dec-aaa111")
    );
    assert!(
        std::fs::read_to_string(r.root().join("CHANGELOG.md"))
            .unwrap()
            .contains("dec-aaa111")
    );
    assert!(
        std::fs::read_to_string(r.root().join("specs/imported.md"))
            .unwrap()
            .contains("dec-aaa111")
    );

    // 3. Re-running finds 0 stale citations left.
    let (code, after) = r.json(&["check", "--fix-citations", "--all", "--json"]);
    assert_eq!(code, 0, "{after}");
    assert_eq!(after["replacements"].as_u64(), Some(0));
}

/// int-76wdsa#ac2: `ktb check --format markdown` and `ktb digest --format markdown`
/// output raw GFM summaries (even when stdout is piped) covering intents/ACs,
/// drift findings, and unsettled assumptions, and `.github/actions/ktb-check/action.yml`
/// is a valid composite action with no embedded checkout.
#[test]
fn markdown_format_and_composite_action_produce_pr_summaries() {
    let r = Repo::new("markdown");
    r.write("ktesio.toml", "[index]\nmodel = \"off\"\n");
    r.write(
        ".ktesio/intents/int-aaa111.md",
        "+++\nid = \"int-aaa111\"\nkind = \"intent\"\ntitle = \"Ship billing API\"\n+++\n\nBilling endpoints.\n\nac1: returns 200 OK\nac2: rejects negative amounts\n",
    );
    r.write(
        ".ktesio/assumptions/asm-bbb222.md",
        "+++\nid = \"asm-bbb222\"\nkind = \"assumption\"\ntitle = \"USD only for v1\"\nconfidence = 0.7\nleash = 2\n+++\n\nAssume single currency.\n",
    );
    r.write(
        ".ktesio/decisions/dec-ccc333.md",
        "+++\nid = \"dec-ccc333\"\nkind = \"decision\"\ntitle = \"Broken link test\"\nlinks = [\"implements:int-999999\"]\n+++\n\nTriggers a drift finding.\n",
    );
    r.write("src/app.rs", "pub fn billing() {}\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "init"]);

    // `ktb check --format markdown` emits raw Markdown even though stdout is piped (non-TTY).
    let chk = r.ktb(&["check", "--all", "--format", "markdown"]);
    assert_eq!(
        chk.status.code(),
        Some(1),
        "broken link error should exit 1"
    );
    let md = String::from_utf8_lossy(&chk.stdout);
    assert!(md.contains("## ❌ Ktesio Build check failed"), "{md}");
    assert!(md.contains("### Intents & Acceptance Checks"), "{md}");
    assert!(md.contains("int-aaa111"), "{md}");
    assert!(md.contains("0/2"), "{md}");
    assert!(md.contains("### Drift Findings"), "{md}");
    assert!(md.contains("broken-link"), "{md}");
    assert!(md.contains("### Open Assumptions"), "{md}");
    assert!(md.contains("asm-bbb222"), "{md}");

    // `ktb digest --format markdown` emits raw Markdown too.
    let dig = r.ktb(&["digest", "--peek", "--format", "markdown"]);
    assert_eq!(
        dig.status.code(),
        Some(0),
        "err: {}",
        String::from_utf8_lossy(&dig.stderr)
    );
    let dmd = String::from_utf8_lossy(&dig.stdout);
    assert!(dmd.contains("## Ktesio Build Digest"), "{dmd}");
    assert!(dmd.contains("### Intents & Acceptance Checks"), "{dmd}");
    assert!(dmd.contains("### Unsettled Assumptions"), "{dmd}");
    assert!(dmd.contains("asm-bbb222"), "{dmd}");
    assert!(dmd.contains("### Drift Findings"), "{dmd}");

    // Conflicting --json + --format markdown is a usage error (exit 2).
    let bad = r.ktb(&["check", "--json", "--format", "markdown"]);
    assert_eq!(bad.status.code(), Some(2));

    // Verify reusable composite action exists and stays clean of actions/checkout.
    let action_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/actions/ktb-check/action.yml");
    let action = std::fs::read_to_string(&action_path).unwrap();
    assert!(action.contains("using: \"composite\""), "{action}");
    assert!(action.contains("--format markdown"), "{action}");
    assert!(action.contains("GITHUB_STEP_SUMMARY"), "{action}");
    assert!(
        !action.contains("actions/checkout"),
        "composite action should not run actions/checkout"
    );
}

/// int-76wdsa#ac3: `ktb tracker pull|push` syncs `.ktesio/intents/` (`ref:` and
/// `[[status]]`) with GitHub Issues via the offline fixture transport without
/// ever overwriting human prose or unrelated GitHub labels.
#[test]
fn tracker_pull_and_push_sync_statuses_preserving_prose_and_labels() {
    let r = Repo::new("tracker");
    r.write(
        "ktesio.toml",
        r#"[index]
model = "off"

[trackers]
github = "acme/widget"
label_prefix = "status:"

[[status]]
name = "backlog"

[[status]]
name = "in-progress"

[[status]]
name = "done"
done = true
"#,
    );
    let prose =
        "Hand-written intent prose that must never be clobbered.\n\nac1: keeps every word intact\n";
    r.write(
        ".ktesio/intents/int-trk111.md",
        &format!(
            "+++\nid = \"int-trk111\"\nkind = \"intent\"\ntitle = \"Add dark mode\"\nref = \"#42\"\ntags = [\"status-backlog\"]\n+++\n\n{prose}"
        ),
    );
    r.write(
        ".ktesio/intents/int-trk222.md",
        "+++\nid = \"int-trk222\"\nkind = \"intent\"\ntitle = \"Export CSV\"\nref = \"#43\"\ntags = [\"status-done\"]\n+++\n\nExport rows cleanly.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "init"]);

    let fixture = r.dir.join("issues.json");
    std::fs::write(
        &fixture,
        r#"{
  "issues": [
    {
      "number": 42,
      "title": "Add dark mode",
      "state": "open",
      "labels": ["enhancement", "status:in-progress"],
      "body": "Original human issue description on GitHub."
    },
    {
      "number": 43,
      "title": "Export CSV",
      "state": "open",
      "labels": ["area:export", "status:in-progress"],
      "body": "Do not overwrite this issue body either!"
    }
  ],
  "patches": []
}"#,
    )
    .unwrap();
    let fx = fixture.to_str().unwrap();

    // 1. `ktb tracker pull` restates int-trk111 from backlog -> in-progress
    //    while preserving human prose verbatim!
    let (code, pulled) = r.json(&["tracker", "pull", "--fixture", fx, "--json"]);
    assert_eq!(code, 0, "{pulled}");
    let updated = pulled["updated"].as_array().unwrap();
    assert_eq!(updated.len(), 2, "{pulled}");
    let chg42 = updated
        .iter()
        .find(|u| u["issue"].as_u64() == Some(42))
        .unwrap();
    assert_eq!(chg42["from"].as_str(), Some("backlog"));
    assert_eq!(chg42["to"].as_str(), Some("in-progress"));
    let new_id = chg42["new_id"].as_str().unwrap();
    let new_rec =
        std::fs::read_to_string(r.root().join(format!(".ktesio/intents/{new_id}.md"))).unwrap();
    assert!(
        new_rec.contains("Hand-written intent prose that must never be clobbered."),
        "pull must preserve intent prose:\n{new_rec}"
    );
    assert!(new_rec.contains("status-in-progress"), "{new_rec}");

    // 2. Move int-trk222 back to `done` locally, then `ktb tracker push`:
    //    closes #43, swaps status label to `status:done`, keeps `area:export`,
    //    and leaves GitHub issue `body` completely untouched!
    let live43 = updated
        .iter()
        .find(|u| u["issue"].as_u64() == Some(43))
        .unwrap()["new_id"]
        .as_str()
        .unwrap();
    let (rc, _) = r.json(&[
        "record",
        "intent",
        "--supersedes",
        live43,
        "--state",
        "done",
        "--json",
    ]);
    assert_eq!(rc, 0);

    let (pc, pushed) = r.json(&["tracker", "push", "--fixture", fx, "--json"]);
    assert_eq!(pc, 0, "{pushed}");
    let pup = pushed["updated"].as_array().unwrap();
    assert_eq!(pup.len(), 1, "{pushed}");
    assert_eq!(pup[0]["issue"].as_u64(), Some(43));
    assert_eq!(pup[0]["state"].as_str(), Some("closed"));
    let lbls: Vec<&str> = pup[0]["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    assert_eq!(lbls, vec!["area:export", "status:done"]);

    // Verify the fixture's issue body was NEVER modified and patch omitted `body`.
    let fx_after: Value =
        serde_json::from_str(&std::fs::read_to_string(&fixture).unwrap()).unwrap();
    let iss43 = fx_after["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["number"].as_u64() == Some(43))
        .unwrap();
    assert_eq!(iss43["state"].as_str(), Some("closed"));
    assert_eq!(
        iss43["body"].as_str(),
        Some("Do not overwrite this issue body either!")
    );
    let patch0 = &fx_after["patches"][0]["patch"];
    assert!(
        patch0.get("body").is_none(),
        "push must never send body: {patch0}"
    );
}
