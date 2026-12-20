//! Explicit selections from a single reviewed set of stale decisions.
use super::verify_repo::Repo;
use serde_json::Value;

fn record(r: &Repo, title: &str, also: bool) -> String {
    let mut args = vec![
        "record",
        "decision",
        "--title",
        title,
        "--subject",
        title,
        "--path",
        "ledger.md",
        "--json",
    ];
    if also {
        args.extend(["--path", "other.md"]);
    }
    r.ok(&args, "Still applies.\n")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn review(r: &Repo) -> Value {
    r.ok(&["check", "--all", "--review", "--json"], "")
}

fn selection<'a>(ids: &[&'a str], digest: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        "check",
        "--json",
        "--note",
        "Reviewed the ledger",
        "--expect",
        digest,
    ];
    for id in ids {
        args.extend(["--confirm", id]);
    }
    args
}

/// int-42d8wr#ac1 int-42d8wr#ac2 int-42d8wr#ac3
#[test]
fn explicit_subset_bound_to_content_and_members() {
    let r = Repo::init("ledger", "selection", None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.put("ledger.md", "Original\n");
    r.put("other.md", "Original\n");
    let r = r.start();
    let ids: Vec<_> = (0..25)
        .map(|i| record(&r, &format!("topic-{i}"), false))
        .collect();
    let both = record(&r, "two-files", true);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "decisions"]);
    r.put("ledger.md", "Reviewed\n");
    r.put("other.md", "Also changed\n");
    let snap = review(&r);
    let human = r.run(&["check", "--all", "--review"], "");
    let display = String::from_utf8(human.stdout).unwrap();
    assert!(
        human.status.success() && display.contains("topic-23") && display.contains("two-files"),
        "{display}"
    );
    assert_eq!(display.matches("ledger.md").count(), 2);
    let groups = snap["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let shared = groups
        .iter()
        .find(|g| g["files"].as_object().unwrap().len() == 1)
        .unwrap();
    assert_eq!(shared["decisions"].as_array().unwrap().len(), 25);
    let digest = shared["digest"].as_str().unwrap();
    let stamp = |id: &str| r.root().join(format!(".ktesio/confirmed/{id}.toml"));
    let selected = [ids[0].as_str(), ids[23].as_str()];
    let args = selection(&selected, digest);
    let reject = |cmd: &[&str]| {
        assert!(!r.run(cmd, "").status.success(), "{cmd:?}");
        assert!(!stamp(&ids[0]).exists());
        assert!(!stamp(&both).exists());
    };
    reject(&selection(&[&ids[0], &both], digest));
    reject(&selection(&[&ids[0], &ids[0]], digest));
    reject(&["check", "--confirm", &ids[0], "--confirm", &ids[1]]);
    reject(&["check", "--confirm", &ids[0], "--expect", digest]);
    reject(&[
        "check",
        "--confirm",
        &ids[0],
        "--confirm",
        &ids[23],
        "--expect",
        digest,
        "--note",
        "--json",
    ]);
    // The second destination must be checked before writing the first.
    std::fs::create_dir_all(stamp(&ids[1]).parent().unwrap()).unwrap();
    let previous = format!("id = \"{}\"\ndate = \"2026-01-01\"\n", ids[1]);
    std::fs::write(stamp(&ids[1]), &previous).unwrap();
    let alias = &ids[23];
    std::os::unix::fs::symlink(stamp(&ids[1]), stamp(alias)).unwrap();
    let linked = review(&r);
    let linked_digest = linked["groups"][0]["digest"].as_str().unwrap();
    reject(&selection(&selected, linked_digest));
    assert_eq!(std::fs::read_to_string(stamp(&ids[1])).unwrap(), previous);
    std::fs::remove_file(stamp(alias)).unwrap();
    std::fs::remove_file(stamp(&ids[1])).unwrap();
    r.put("ledger.md", "Changed during review\n");
    reject(&args);
    r.put("ledger.md", "Reviewed\n");
    let path = format!(".ktesio/decisions/{}.md", ids[4]);
    let original = std::fs::read_to_string(r.root().join(&path)).unwrap();
    r.put(&path, &format!("{original}New terms\n"));
    reject(&args);
    r.put(&path, &original);
    let result = r.ok(&args, "");
    assert_eq!(result.as_array().unwrap().len(), 2);
    for id in selected {
        assert!(
            std::fs::read_to_string(stamp(id))
                .unwrap()
                .contains("Reviewed the ledger")
        );
    }
    assert!(!stamp(&ids[1]).exists());
    assert!(!stamp(&both).exists());
    let count = || {
        r.ok(&["check", "--all", "--json"], "")["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "stale")
            .count()
    };
    assert_eq!(count(), 24);
    // int-42d8wr#ac2 int-42d8wr#ac3 A different record cannot borrow this stamp.
    let content = std::fs::read_to_string(stamp(&ids[0])).unwrap();
    std::fs::write(stamp(&ids[1]), content).unwrap();
    assert_eq!(count(), 24, "a stamp under a different ID proves nothing");
    std::fs::remove_file(stamp(&ids[1])).unwrap();
    r.put("ledger.md", "Next edit\n");
    assert_eq!(count(), 26);
}

/// int-42d8wr#ac2 int-42d8wr#ac3
#[test]
fn extra_path_invalidates_review_and_previous_files_keep_their_stamps() {
    let r = Repo::init("ledger", "paths", None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.put("ledger.md", "Original\n");
    r.put("other.md", "Original\n");
    let r = r.start();
    let a = record(&r, "both", true);
    let b = record(&r, "ledger", false);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "decisions"]);
    r.put("ledger.md", "Entry\n");
    let first = review(&r);
    let stale = selection(&[&b, &a], first["groups"][0]["digest"].as_str().unwrap());
    std::fs::remove_file(r.root().join("other.md")).unwrap();
    assert!(!r.run(&stale, "").status.success());
    assert!(
        !r.root()
            .join(format!(".ktesio/confirmed/{b}.toml"))
            .exists()
    );
    let current = review(&r);
    let group = current["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["files"]["other.md"] == "")
        .unwrap();
    r.ok(&selection(&[&a], group["digest"].as_str().unwrap()), "");
    r.put("ledger.md", "Different entry\n");
    let update = review(&r);
    assert_eq!(update["groups"].as_array().unwrap().len(), 1);
    let group = &update["groups"][0];
    assert_eq!(group["decisions"].as_array().unwrap().len(), 2);
    r.ok(&selection(&[&a, &b], group["digest"].as_str().unwrap()), "");
    assert_eq!(review(&r)["groups"], serde_json::json!([]));
    r.put("other.md", "Restored with changes\n");
    assert_eq!(review(&r)["groups"][0]["decisions"][0]["id"], a);
}
