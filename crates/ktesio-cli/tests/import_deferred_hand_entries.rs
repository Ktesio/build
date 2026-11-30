//! End-to-end: a deferred-work entry a person already recorded as an
//! intent is left to that intent, and `APPLIED` or `not deferred` closes
//! an entry.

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
    /// An intent a person recorded: no `source`, `ref` when given.
    fn hand(&self, id: &str, title: &str, r#ref: &str, body: &str) {
        let r#ref = if r#ref.is_empty() {
            String::new()
        } else {
            format!("ref = \"{}\"\n", r#ref)
        };
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = '{title}'\ncreated = \"2026-11-29\"\ntags = [\"bmad\", \"deferred\", \"import-gap\", \"status-open\"]\n{}+++\n\n{body}\n",
                r#ref
            ),
        );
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

const PATH: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

const LEDGER: &str = "# Deferred work

## Deferred from: code review of 6-2 (2026-07-06)

- Rate limits are per process, not per tenant.

**(d) NIT-2 — cosmetic dedup in the port (the two no-op collapse methods + repeated
`readStringField` guards).** Cosmetic only; left as-is.

**N2 — the `Deno.serve` handler glue in `index.ts` is grep-verified only.** There
is no Deno runtime in the harness.

**Q7 — the retry budget resets on every deploy.** Noticed in passing.

**Z9 — the audit log rotates daily without a size cap.** Seen in staging.

**P1 — short.** Kept as a reminder for the next pass.

**N1 — vacuous fetcherCalled dormancy assertion (APPLIED in 6.3, not deferred).** Kept for the record.

**N3 — the port retries twice on a timeout.** The fix was applied to the adapter only.

**R5 — the export queue drops jobs on restart, part one.** First.

**R5 — the export queue drops jobs on restart, part two.** Second.

**K4 — the webhook signer accepts expired keys.** Seen once.
";

fn titles(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect()
}

/// int-818dyr#ac1, int-818dyr#ac2, int-818dyr#ac3
#[test]
fn ledger_entries_a_person_recorded_are_left_to_their_intents() {
    let r = Repo::new("import-deferred-hand-entries");
    r.put(PATH, LEDGER);
    // int-818dyr#ac1: by its bold lead, verbatim in the body; the `ref`
    // names the ledger.
    r.hand(
        "int-h00001",
        "Deferred: (d) NIT-2 — cosmetic dedup in the port (the two no-op collapse methods + repeated readStringField...",
        PATH,
        "**(d) NIT-2 — cosmetic dedup in the port (the two no-op collapse methods + repeated\n`readStringField` guards).** Cosmetic only; left as-is.\n\nRecorded by hand: import missed this paragraph.",
    );
    // int-818dyr#ac1: by its title; the body names the ledger.
    r.hand(
        "int-h00002",
        "Deferred: N2 — the Deno.serve handler glue in index.ts is grep-verified only",
        "",
        &format!("Recorded by hand. Source: line 10 of {PATH}."),
    );
    // int-818dyr#ac2: two intents could stand for one entry.
    for id in ["int-h00003", "int-h00004"] {
        r.hand(
            id,
            "Deferred: Q7 — the retry budget resets on every deploy",
            PATH,
            "Why.",
        );
    }
    // int-818dyr#ac2: the same lead, from another ledger.
    r.hand(
        "int-h00005",
        "Deferred: Z9 — the audit log rotates daily without a size cap",
        "docs/other/deferred-work.md",
        "Seen in staging.",
    );
    // int-818dyr#ac2: an entry whose location another entry shares.
    r.hand(
        "int-h00007",
        "Deferred: R5 — the export queue drops jobs on restart, part one",
        PATH,
        "First.",
    );
    // int-818dyr#ac2: a body that names a longer path, not this ledger.
    r.hand(
        "int-h00008",
        "Deferred: K4 — the webhook signer accepts expired keys",
        "",
        &format!("Copied from old/{PATH}."),
    );
    // int-818dyr#ac2: a lead too short to tell entries apart.
    r.hand("int-h00006", "Deferred: P1 — short", PATH, "P1 — short.");

    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let mut matched: Vec<(String, String)> = dry["matched"]
        .as_array()
        .unwrap_or_else(|| panic!("{dry}"))
        .iter()
        .map(|m| {
            (
                m["id"].as_str().unwrap().to_string(),
                m["story"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    matched.sort();
    assert_eq!(matched.len(), 2, "{dry}");
    assert_eq!(matched[0].0, "int-h00001");
    assert!(
        matched[0].1.starts_with(&format!("{PATH}@p/(d) NIT-2")),
        "{dry}"
    );
    assert_eq!(matched[1].0, "int-h00002");
    assert!(matched[1].1.starts_with(&format!("{PATH}@p/N2")), "{dry}");
    let t = titles(&dry);
    for gone in ["Deferred: (d) NIT-2", "Deferred: N2"] {
        assert!(!t.iter().any(|x| x.starts_with(gone)), "{gone}: {t:?}");
    }
    for kept in [
        "Deferred: Rate limits",
        "Deferred: Q7",
        "Deferred: Z9",
        "Deferred: P1",
        "Deferred: N1",
        "Deferred: N3",
        "Deferred: R5 — the export queue drops jobs on restart, part one",
        "Deferred: R5 — the export queue drops jobs on restart, part two",
        "Deferred: K4",
    ] {
        assert!(t.iter().any(|x| x.starts_with(kept)), "{kept}: {t:?}");
    }

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(out["matched"].as_array().map(Vec::len), Some(2), "{out}");
    let status = |start: &str| -> String {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"].as_str().unwrap().starts_with(start))
            .unwrap_or_else(|| panic!("{start}: {out}"));
        let text = std::fs::read_to_string(
            r.root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap())),
        )
        .unwrap();
        ["status-done", "status-open"]
            .into_iter()
            .find(|s| text.contains(&format!("\"{s}\"")))
            .unwrap_or("")
            .to_string()
    };
    // int-818dyr#ac3: `APPLIED` closes it, a lower-case `applied` does not.
    assert_eq!(status("Deferred: N1"), "status-done");
    assert_eq!(status("Deferred: N3"), "status-open");

    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(
        again["matched"].as_array().map(Vec::len),
        Some(2),
        "{again}"
    );
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}
