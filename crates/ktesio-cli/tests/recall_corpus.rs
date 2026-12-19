//! `scripts/bench-recall.py` holds its floors to the records of one pinned
//! commit, so the records a change adds move only the figures it prints for
//! HEAD. Each test copies the script into a small repo of its own.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(["-c", "user.email=t@example.com", "-c", "user.name=t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A repo with three decisions and a source file at the pinned commit, the
/// script, and a question set that pins that commit.
struct Repo {
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-corpus-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = Repo { dir };
        std::fs::create_dir_all(r.path().join("src")).unwrap();
        std::fs::create_dir_all(r.dir.join("home")).unwrap();
        git(&r.path(), &["init", "-q", "-b", "main"]);
        r.write("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.write("src/kettle.rs", "/// Boil the kettle.\npub fn boil() {}\n");
        for (id, title) in [
            ("dec-000001", "Lanterns burn the fat of whales and seals"),
            ("dec-000002", "Harbour gates open at high tide"),
            ("dec-000003", "Bakers start before dawn"),
        ] {
            r.record(id, title, "Settled long ago.");
        }
        let pin = r.commit();
        r.write(
            "scripts/bench-recall.json",
            &serde_json::json!({
                "corpus": pin,
                "recall": [
                    ["which oil do the lanterns burn", ["dec-000001"]],
                    ["when do the harbour gates open", ["dec-000002"]],
                ],
                "pack": [["boil the kettle", "src/kettle.rs"]],
            })
            .to_string(),
        );
        for f in ["scripts/bench-recall.py", "scripts/bench_lines.py"] {
            // Not run: python3 reads them.
            std::fs::copy(root().join(f), r.path().join(f)).unwrap();
        }
        r.commit();
        r
    }
    fn path(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn write(&self, file: &str, text: &str) {
        let p = self.path().join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn record(&self, id: &str, title: &str, body: &str) {
        self.write(
            &format!(".ktesio/decisions/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"{title}\"\n\
                 created = \"2026-12-01\"\n+++\n\n{body}\n"
            ),
        );
    }
    fn commit(&self) -> String {
        git(&self.path(), &["add", "-A"]);
        git(&self.path(), &["commit", "-qm", "c"]);
        git(&self.path(), &["rev-parse", "HEAD"])
    }
    /// Twenty decisions that answer the lantern question better by its words.
    fn add_decoys(&self) {
        for i in 0..20 {
            self.record(
                &format!("dec-1000{i:02}"),
                &format!("Lanterns burn oil {i}"),
                "The lanterns burn oil.",
            );
        }
        self.commit();
    }
    /// The script of the checkout at `at`, with every floor set to `floor`:
    /// its exit code, stdout and stderr.
    fn bench(&self, at: &Path, floor: &str) -> (Option<i32>, String, String) {
        let out = Command::new("python3")
            .arg(at.join("scripts/bench-recall.py"))
            .arg(env!("CARGO_BIN_EXE_ktb"))
            .args(["--model", "off"])
            .env("BENCH_RECALL_FLOOR", floor)
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/.ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            // Importing the shared module must not leave a file in the repo.
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("GITHUB_ACTIONS")
            .env_remove("BENCH_OUT")
            .output()
            .expect("python3 runs");
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.code(), text(&out.stdout), text(&out.stderr))
    }
}

/// The lines that start with `start`, without the time per call.
fn lines(out: &str, start: &str) -> Vec<String> {
    let found: Vec<String> = out
        .lines()
        .filter(|l| l.starts_with(start))
        .map(|l| l.split(" median ").next().unwrap().to_string())
        .collect();
    assert!(!found.is_empty(), "no {start:?} line:\n{out}");
    found
}

/// int-asf52b#ac1, int-asf52b#ac2: twenty new decisions that outrank an
/// expected one leave the gated figures and the exit code alone; the figures
/// for HEAD fall, with a warning.
#[test]
fn new_records_move_the_live_figures_and_not_the_gate() {
    let r = Repo::new("decoys");
    let (code, before, err) = r.bench(&r.path(), "1.0");
    assert_eq!(code, Some(0), "{before}\n{err}");
    assert!(
        lines(&before, "recall:")[0].contains("hit@1 2/2 100%"),
        "{before}"
    );
    r.add_decoys();
    let (code, after, err) = r.bench(&r.path(), "1.0");
    assert_eq!(code, Some(0), "{after}\n{err}");
    for set in ["recall:", "pack:"] {
        assert_eq!(lines(&before, set), lines(&after, set));
    }
    assert!(
        lines(&before, "live recall:")[0].contains("hit@1 2/2 100%"),
        "{before}"
    );
    assert!(
        lines(&after, "live recall:")[0].contains("hit@1 1/2 50%"),
        "{after}"
    );
    assert!(
        after.contains("warning: live recall hit@1 1/2 is 1 question under its 100% floor"),
        "{after}"
    );
}

/// int-asf52b#ac1: the gate still fails, on the pinned figures alone.
#[test]
fn a_miss_on_the_pinned_records_fails() {
    let r = Repo::new("gate");
    // The same decoys, pinned: the question's answer is out of the top five.
    r.add_decoys();
    let pin = git(&r.path(), &["rev-parse", "HEAD"]);
    let set = r.path().join("scripts/bench-recall.json");
    let mut data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&set).unwrap()).unwrap();
    data["corpus"] = pin.into();
    r.write("scripts/bench-recall.json", &data.to_string());
    r.commit();
    let (code, out, err) = r.bench(&r.path(), "0.9");
    assert_eq!(code, Some(1), "{out}\n{err}");
    assert!(out.contains("FLOOR recall hit@5 1/2 50% < 90%"), "{out}");
}

/// A decision replaced since the pin: the question takes either id, so the
/// old one answers in the corpus and the new one in HEAD. A question none of
/// whose ids the corpus holds can't be gated.
#[test]
fn a_replaced_decision_keeps_its_question() {
    let r = Repo::new("replaced");
    let set = r.path().join("scripts/bench-recall.json");
    let mut data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&set).unwrap()).unwrap();
    r.write(
        ".ktesio/decisions/dec-000009.md",
        "+++\nid = \"dec-000009\"\nkind = \"decision\"\ntitle = \"Lanterns burn colza oil\"\n\
         created = \"2026-12-02\"\nsupersedes = [\"dec-000001\"]\n+++\n\nNo more whales.\n",
    );
    data["recall"][0][1] = serde_json::json!(["dec-000001", "dec-000009"]);
    r.write("scripts/bench-recall.json", &data.to_string());
    r.commit();
    let (code, out, err) = r.bench(&r.path(), "1.0");
    assert_eq!(code, Some(0), "{out}\n{err}");
    for set in ["recall:", "live recall:"] {
        assert!(lines(&out, set)[0].contains("hit@1 2/2 100%"), "{out}");
    }

    data["recall"][0][1] = serde_json::json!(["dec-000009"]);
    r.write("scripts/bench-recall.json", &data.to_string());
    r.commit();
    let (code, out, _) = r.bench(&r.path(), "1.0");
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("not in the corpus") && out.contains("dec-000009"),
        "{out}"
    );
}

/// int-asf52b#ac1: a checkout without the pinned commit, as CI makes, gets
/// it from origin; one that cannot says which commit is missing.
#[test]
fn a_shallow_checkout_fetches_the_pinned_commit() {
    let r = Repo::new("shallow");
    let origin = format!("file://{}", r.path().display());
    git(&r.dir, &["clone", "-q", "--depth=1", &origin, "shallow"]);
    let shallow = r.dir.join("shallow");
    let (code, out, err) = r.bench(&shallow, "1.0");
    assert_eq!(code, Some(0), "{out}\n{err}");
    assert!(
        lines(&out, "recall:")[0].contains("hit@1 2/2 100%"),
        "{out}"
    );
    git(&shallow, &["remote", "remove", "origin"]);
    let (code, _, err) = r.bench(&shallow, "1.0");
    assert_eq!(code, Some(1), "{err}");
    assert!(
        err.contains("pinned commit") && !err.contains("Traceback"),
        "{err}"
    );
}

/// int-asf52b#ac8: the script prints the room over each floor on the pinned
/// records, with the recorded figure for no model beside it, and says when
/// a figure is not the recorded one.
#[test]
fn the_margin_is_printed_and_a_stale_record_is_named() {
    let r = Repo::new("margin");
    let set = r.path().join("scripts/bench-recall.json");
    let mut data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&set).unwrap()).unwrap();
    let all =
        serde_json::json!({"recall": {"1": 2, "3": 2, "5": 2}, "pack": {"1": 1, "3": 1, "5": 1}});
    data["measured"] = serde_json::json!({"date": "2026-12-01", "on": all, "off": all});
    r.write("scripts/bench-recall.json", &data.to_string());
    r.commit();
    let (code, out, err) = r.bench(&r.path(), "0.5");
    assert_eq!(code, Some(0), "{out}\n{err}");
    let margin =
        "  margin recall hit@1: 1 question above its 50% floor; with no model 2/2, 1 above\n";
    assert!(out.contains(margin), "{out}");
    assert!(!out.contains("recorded"), "{out}");

    data["measured"]["off"]["recall"]["1"] = 1.into();
    r.write("scripts/bench-recall.json", &data.to_string());
    r.commit();
    let (code, out, err) = r.bench(&r.path(), "0.5");
    assert_eq!(code, Some(0), "{out}\n{err}");
    let stale = "  recall hit@1 is 2/2, recorded 1 on 2026-12-01: update \"measured\" in scripts/bench-recall.json\n";
    assert!(out.contains(stale), "{out}");
}

/// int-asf52b#ac8: the recorded figures pass every floor with the model on
/// and miss it with the model off, so broken embeddings fail; the site and
/// the search page say the same figures.
#[test]
fn the_recorded_margins_hold_and_the_docs_agree() {
    let read = |f: &str| std::fs::read_to_string(root().join(f)).unwrap();
    let data: serde_json::Value = serde_json::from_str(&read("scripts/bench-recall.json")).unwrap();
    let hits = |mode: &str, set: &str, k: &str| {
        data["measured"][mode][set][k]
            .as_u64()
            .unwrap_or_else(|| panic!("no measured {mode} {set} hit@{k}"))
    };
    let search = read("docs/content/docs/search.md");
    let facts = read("docs/data/facts.toml");
    for (set, k, floor) in [("recall", "1", 62), ("recall", "5", 84), ("pack", "5", 80)] {
        let n = data[set].as_array().unwrap().len() as u64;
        let (on, off) = (hits("on", set, k), hits("off", set, k));
        let pct = |h: u64| (h as f64 * 100.0 / n as f64).round() as u64;
        assert!(
            on * 100 >= floor * n,
            "{set} hit@{k}: {on}/{n} under {floor}%"
        );
        assert!(
            off * 100 < floor * n,
            "{set} hit@{k}: {off}/{n} passes {floor}%"
        );
        for h in [on, off] {
            let said = format!("{}% ({h} of {n})", pct(h));
            assert!(search.contains(&said), "search.md does not say {said:?}");
            for said in [format!("{h} of {n}"), format!("{}%", pct(h))] {
                assert!(facts.contains(&said), "facts.toml does not say {said:?}");
            }
        }
    }
    // Where the figures at 2,000 and 10,000 records are, and what prints them.
    let row = facts
        .split("\n[[")
        .find(|r| r.starts_with("measured_only]]") && r.contains("10,000 records"))
        .expect("facts.toml has a row for 10,000 records");
    for part in ["2,000", "held = \"scripts/bench-scale.py\"", "on Linux"] {
        assert!(row.contains(part), "{part:?} in {row}");
    }
}

/// int-asf52b#ac1: the real set pins a full commit id that HEAD's history
/// holds (CI's checkout has no history to look in), and the floors read the
/// same wherever they are stated.
#[test]
fn the_pin_is_on_main_and_the_floors_agree() {
    let read = |f: &str| std::fs::read_to_string(root().join(f)).unwrap();
    let data: serde_json::Value = serde_json::from_str(&read("scripts/bench-recall.json")).unwrap();
    let pin = data["corpus"].as_str().expect("a pinned commit");
    assert!(
        pin.len() == 40 && pin.bytes().all(|b| b.is_ascii_hexdigit()),
        "{pin}"
    );
    if git(&root(), &["rev-parse", "--is-shallow-repository"]) == "false" {
        git(&root(), &["merge-base", "--is-ancestor", pin, "HEAD"]);
    }
    assert!(
        read("scripts/bench-recall.py")
            .contains(r#"FLOORS = {"recall": {1: 0.62, 5: 0.84}, "pack": {5: 0.80}}"#),
        "the floors moved: update the texts below, then this test"
    );
    for (file, text) in [
        (
            ".github/workflows/ci.yml",
            "recall hit@1 >= 62% and hit@5 >= 84%, pack hit@5 >= 80%",
        ),
        (
            "AGENTS.md",
            "recall hit@1 >= 62%, hit@5 >= 84%; pack hit@5 >= 80%",
        ),
        (
            "docs/content/docs/development.md",
            "recall hit@1 >= 62% and hit@5 >= 84%, pack hit@5 >= 80%",
        ),
        (
            "docs/content/docs/search.md",
            "hit@1 ≥ 62%, hit@5 ≥ 84% |\n| `ktb pack` | hit@5 ≥ 80% |",
        ),
        ("docs/data/facts.toml", "limit = \"at least 62% and 84%\""),
    ] {
        assert!(read(file).contains(text), "{file} does not say {text:?}");
    }
}
