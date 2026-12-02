//! End-to-end: a dated label that shares its paragraph with a story
//! criterion's requirement is left out of the check, as a label standing
//! alone already is.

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
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o: Output = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Every `acN: text` line of the live intents imported from `file`.
    fn checks(&self, out: &Value, file: &str) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for it in out["items"].as_array().unwrap() {
            if it["kind"] != "intent" || !it["source"].as_str().unwrap().contains(file) {
                continue;
            }
            let p = self
                .root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap()));
            for l in std::fs::read_to_string(p).unwrap().lines() {
                if let Some((n, t)) = l.split_once(": ")
                    && n.strip_prefix("ac")
                        .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
                {
                    v.push((n.to_string(), t.to_string()));
                }
            }
        }
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

/// A story whose criteria open with dated labels in the forms seen in the
/// wild, and near misses that must keep their text.
const STORY: &str = "# Story KIT-8.12: Restore on wake

## Acceptance Criteria

### AC7 — The writer never runs for a wake that did not establish memory

**AMENDED 2026-08-17 (reviewer gate, BLOCKER):** The writer replicates only after a hydrate.

### AC2c — The bulk set is everything, unless the user opts out

**DECIDED 2026-08-18 (owner, D-8).** Two questions were open and both are settled.

### AC2d — The writer has a driver

**ADDED 2026-08-18 (owner, D-13). AMENDED later the same day.** A driver wakes the writer.

### AC3 — A label alone before the requirement

**Amended 2026-09-01 (narrowed):**

The databases keep their own path.

### AC4 — A bold requirement with no date

**Never** the old path: the archive is read first.

### AC5 — A date that is not a label's

**v2 2026-08-17:** the second version stays as written.

### AC6 — A date later in the bold

**The cut on 2026-08-17** keeps its text.

### AC8 — A bold reference inside the label

**AMENDED 2026-08-17 (see **FR-2**):** The writer keeps FR-2.

### FR-9: Restore order

**RULED 2026-09-06, now buildable:** The newest snapshot wins.
";

/// int-8v3qtj#ac1, int-8v3qtj#ac2: each check holds the requirement after a
/// dated label that opens its paragraph; a label with no date, a date
/// after other words, a word that is not a capitalised one or a bold
/// inside the label keep their text; a second import finds nothing to change.
#[test]
fn a_dated_label_before_the_requirement_is_left_out() {
    let r = Repo::new("import-dated-label");
    r.put(&format!("{IA}/8-12-restore-on-wake.md"), STORY);
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "8-12-restore-on-wake");
    let texts: Vec<&str> = got.iter().map(|c| c.1.as_str()).collect();
    assert_eq!(
        texts,
        [
            "The writer never runs for a wake that did not establish memory — The writer replicates only after a hydrate.",
            "AC2c — The bulk set is everything, unless the user opts out — Two questions were open and both are settled.",
            "AC2d — The writer has a driver — A driver wakes the writer.",
            "A label alone before the requirement — The databases keep their own path.",
            "A bold requirement with no date — Never the old path: the archive is read first.",
            "A date that is not a label's — v2 2026-08-17: the second version stays as written.",
            "A date later in the bold — The cut on 2026-08-17 keeps its text.",
            "A bold reference inside the label — AMENDED 2026-08-17 (see FR-2): The writer keeps FR-2.",
            "FR-9: Restore order — The newest snapshot wins.",
        ],
        "{got:?}"
    );
    // int-8v3qtj#ac2: the source number is kept, and nothing changes on a
    // second import.
    assert!(got.iter().any(|c| c.0 == "ac7"), "{got:?}");
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}

/// int-8v3qtj#ac2: a record an older import wrote with the label in its
/// check keeps that check's number when the check loses the label.
#[test]
fn a_check_written_with_its_label_keeps_its_number() {
    let r = Repo::new("import-dated-label-renumber");
    let file = format!("{IA}/8-12-restore-on-wake.md");
    r.put(&file, STORY);
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "8-12-restore-on-wake");
    let fr = got
        .iter()
        .find(|c| c.1.starts_with("FR-9"))
        .map(|c| c.0.clone())
        .unwrap();
    // As ktb 0.0.20 wrote it: the label in the check, under number 40,
    // and another hash, so the next import rewrites the record.
    let id = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| {
            i["source"]
                .as_str()
                .unwrap()
                .contains("8-12-restore-on-wake")
        })
        .map(|i| i["id"].as_str().unwrap().to_string())
        .unwrap();
    let rec = r.root().join(format!(".ktesio/intents/{id}.md"));
    let text = std::fs::read_to_string(&rec).unwrap();
    let old = text
        .replace(
            &format!("{fr}: FR-9: Restore order — The newest snapshot wins."),
            "ac40: FR-9: Restore order — RULED 2026-09-06, now buildable: The newest snapshot wins.",
        )
        .replace("8-12-restore-on-wake.md#", "8-12-restore-on-wake.md#0");
    assert_ne!(old, text);
    std::fs::write(&rec, old).unwrap();
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    let now = r.checks(&again, "8-12-restore-on-wake");
    assert!(
        now.iter()
            .any(|c| c.0 == "ac40" && c.1 == "FR-9: Restore order — The newest snapshot wins."),
        "{now:?}"
    );
}
