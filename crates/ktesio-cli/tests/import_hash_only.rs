//! End-to-end: a live imported record that differs from what import would
//! write only in the hash of its `source` is left as it is.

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
        std::fs::create_dir_all(dir.join("repo/.ktesio/decisions")).unwrap();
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
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn records(&self) -> usize {
        std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .count()
            + std::fs::read_dir(self.root().join(".ktesio/decisions"))
                .unwrap()
                .count()
    }
    /// Rewrite a record file in place, as a person keeping it by hand.
    fn edit(&self, id: &str, f: impl Fn(&str) -> String) {
        let rel = format!(".ktesio/intents/{id}.md");
        let t = self.read(&rel);
        self.put(&rel, &f(&t));
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn items(out: &Value) -> &Vec<Value> {
    out["items"].as_array().unwrap()
}

fn item<'a>(out: &'a Value, at: &str) -> &'a Value {
    items(out)
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains(at))
        .unwrap_or_else(|| panic!("no item from {at}: {out}"))
}

/// The record's `source` with another hash after `#`.
fn rehash(text: &str) -> String {
    text.lines()
        .map(|l| match l.strip_prefix("source = \"") {
            Some(s) => {
                let (at, _) = s.rsplit_once('#').unwrap();
                format!("source = \"{at}#0badc0de\"")
            }
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

const EPICS: &str = "# Shop - Epic Breakdown

## Epic 1: Accounts

People sign in and out.

### Story 1.1: Sign in

- a user signs in with a password

### Story 1.2: Sign out

- a user signs out from any page

## Epic 2: Export

Rows leave the shop.

### Story 2.1: CSV

- rows export as CSV

## Epic 3: Search

People find products.

### Story 3.1: Find by name

- a name finds its product
";

/// int-vcmm0f: a record kept by hand after its links were changed, with the
/// hash an earlier import gave it, is not superseded by a copy of itself.
#[test]
fn a_record_that_differs_only_in_its_hash_stays() {
    let r = Repo::new("import-hash-only");
    let epics = "_bmad-output/planning-artifacts/epics.md";
    r.put(epics, EPICS);
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    let id = |at: &str| item(&first, at)["id"].as_str().unwrap().to_string();
    let (e1, e2, e3, s12) = (
        id("@Epic 1:"),
        id("@Epic 2:"),
        id("@Epic 3:"),
        id("@Story 1.2"),
    );
    // Story 1.2 is kept by hand; its copy retired; epic 1's link moved onto
    // it by hand, its old hash kept.
    r.put(
        ".ktesio/intents/int-hand12.md",
        &format!(
            "+++\nid = \"int-hand12\"\nkind = \"intent\"\ntitle = \"SHOP-1.2: Sign out\"\ncreated = \"2026-11-01\"\ntags = [\"bmad\", \"story\"]\nref = \"{epics}\"\n+++\n\nac1: a user signs out from any page\n"
        ),
    );
    r.put(
        ".ktesio/decisions/dec-retyr1.md",
        &format!(
            "+++\nid = \"dec-retyr1\"\nkind = \"decision\"\ntitle = \"Retire the imported copy\"\ncreated = \"2026-11-01\"\nsupersedes = [\"{s12}\"]\ntags = [\"history\"]\n+++\n\nThe story kept by hand stays.\n"
        ),
    );
    r.edit(&e1, |t| {
        t.replace(&format!("depends_on:{s12}"), "depends_on:int-hand12")
    });
    // Epic 2: another hash, and its story's text changed: its link must
    // follow the story's new record.
    r.edit(&e2, rehash);
    r.put(
        epics,
        &EPICS.replace("rows export as CSV", "rows export as CSV with a header"),
    );
    // Epic 3: another hash and another body.
    r.edit(&e3, |t| {
        rehash(t).replace("People find products.", "People find.")
    });
    let kept = r.read(&format!(".ktesio/intents/{e1}.md"));
    let before = r.records();

    // int-vcmm0f#ac1: the dry run counts epic 1 as same, with its own id.
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let one = item(&dry, "@Epic 1:");
    assert_eq!(one["state"], "same", "{dry}");
    assert_eq!(one["id"], e1.as_str(), "{dry}");
    // int-vcmm0f#ac2: a changed story, or a changed body, is a difference.
    for at in ["@Epic 2:", "@Epic 3:", "@Story 2.1"] {
        assert_eq!(item(&dry, at)["state"], "changed", "{at}: {dry}");
    }
    assert_eq!(dry["counts"]["intent:changed"], 3, "{dry}");

    // int-vcmm0f#ac3: check names the epics that will change, not epic 1.
    let check = r.run(&["check", "--json"]);
    let check = String::from_utf8_lossy(&check.stdout);
    assert!(check.contains("source-changed"), "{check}");
    for id in [&e2, &e3] {
        assert!(check.contains(id.as_str()), "{id}: {check}");
    }
    assert!(!check.contains(&e1), "{check}");

    // int-vcmm0f#ac1: the import writes the three changed records only and
    // leaves epic 1's file as it was.
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(item(&out, "@Epic 1:")["state"], "same", "{out}");
    assert_eq!(r.records(), before + 3);
    assert_eq!(r.read(&format!(".ktesio/intents/{e1}.md")), kept);
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(
        items(&again).iter().all(|i| i["state"] == "same"),
        "{again}"
    );
    assert_eq!(r.records(), before + 3);

    // int-vcmm0f#ac2: a link that differs is a difference too.
    r.edit(&e1, |t| {
        t.replace("depends_on:int-hand12", "depends_on:int-hand99")
    });
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(item(&dry, "@Epic 1:")["state"], "changed", "{dry}");
}
