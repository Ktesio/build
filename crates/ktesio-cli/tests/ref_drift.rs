//! End-to-end: a record written by hand from a document named in its `ref`
//! gets a `ref-changed` finding when that document, or its section, changed
//! after the record was committed.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// A record of `kind` written by hand, with `ref` and `tags`.
    fn record(&self, kind: &str, id: &str, title: &str, r#ref: &str, extra: &str) {
        let dir = if kind == "intent" {
            "intents"
        } else {
            "decisions"
        };
        self.put(
            &format!(".ktesio/{dir}/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{title}\"\ncreated = \"2026-11-30\"\n{extra}ref = \"{}\"\n+++\n\nac1: {title}\n",
                r#ref.replace('"', "\\\"")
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
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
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
    /// The `ref-changed` findings of a `check` with `args`.
    fn found(&self, args: &[&str]) -> Vec<Value> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let out = self.json(&a);
        assert_eq!(out["ok"], true, "{out}");
        out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "ref-changed")
            .cloned()
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PRD: &str = "docs/prd.md";

fn prd(refunds: &str, export: &str) -> String {
    format!(
        "# PRD\n\n## Functional Requirements\n\n### FR-55: Export\n\n{export}\n\n```sh\n# not a heading\n```\n\n### FR-56: Refunds\n\n{refunds}\n\n## Success Criteria\n\n- People pay.\n"
    )
}

/// The ids a finding names in its message, among `ids`.
fn named<'a>(f: &Value, ids: &[&'a str]) -> Vec<&'a str> {
    let m = f["msg"].as_str().unwrap();
    ids.iter().copied().filter(|id| m.contains(id)).collect()
}

const IDS: [&str; 7] = [
    "int-fr55aa",
    "int-fr56aa",
    "int-anch0r",
    "int-wh0ee1",
    "int-trk0aa",
    "int-d0ne0a",
    "dec-n0dcc1",
];

/// int-xenp4z#ac1, int-xenp4z#ac2, int-xenp4z#ac3, int-xenp4z#ac4
#[test]
fn ref_records_are_named_when_their_document_changes() {
    let r = Repo::new("ref-drift");
    r.put(PRD, &prd("A refund is made within 7 days.", "CSV export."));
    // By title, by anchor, the whole file; none of the rest.
    r.record("intent", IDS[0], "FR-55: Export", PRD, "");
    r.record("intent", IDS[1], "FR-56: Refunds", PRD, "");
    r.record(
        "intent",
        IDS[2],
        "Refund rules",
        &format!("{PRD}@FR-56: Refunds"),
        "",
    );
    r.record("intent", IDS[3], "The whole PRD", PRD, "");
    r.record("intent", IDS[4], "Tracker work", "#45", "");
    r.record(
        "intent",
        IDS[5],
        "FR-56: Refunds",
        PRD,
        "tags = [\"status-done\"]\n",
    );
    r.record("decision", IDS[6], "Not a file", "docs/gone.md", "");
    r.commit("records");
    assert!(r.found(&[]).is_empty());
    assert!(r.found(&["--all"]).is_empty());

    // int-xenp4z#ac1: FR-56 is rewritten; not committed yet.
    r.put(PRD, &prd("A refund is made within 14 days.", "CSV export."));
    let f = r.found(&[]);
    assert_eq!(f.len(), 1, "one finding per document: {f:?}");
    assert_eq!(f[0]["severity"], "warn");
    let msg = f[0]["msg"].as_str().unwrap();
    assert!(msg.contains(PRD) && msg.contains("`ref`"), "{msg}");
    // int-xenp4z#ac2, int-xenp4z#ac3: the section by title or anchor, the whole
    // file when no heading names it; not FR-55, a tracker ref, a done
    // intent or a file that does not exist.
    assert_eq!(named(&f[0], &IDS), [IDS[1], IDS[2], IDS[3]], "{msg}");

    // int-xenp4z#ac1: committed, only `--all` looks back.
    r.commit("refunds in 14 days");
    assert!(r.found(&[]).is_empty());
    let f = r.found(&["--all"]);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(named(&f[0], &IDS), [IDS[1], IDS[2], IDS[3]]);

    // int-xenp4z#ac4: a record superseding one, committed after the change,
    // clears it; while it is not committed it gets nothing either.
    r.record(
        "intent",
        "int-fr56bb",
        "FR-56: Refunds",
        PRD,
        "supersedes = [\"int-fr56aa\"]\n",
    );
    let f = r.found(&["--all"]);
    assert_eq!(named(&f[0], &IDS), [IDS[2], IDS[3]]);
    assert!(!f[0]["msg"].as_str().unwrap().contains("int-fr56bb"));
    r.commit("restate FR-56");
    let f = r.found(&["--all"]);
    assert_eq!(named(&f[0], &IDS), [IDS[2], IDS[3]]);
    assert!(!f[0]["msg"].as_str().unwrap().contains("int-fr56bb"));

    // int-xenp4z#ac2: an edit to FR-55 alone names only what reads it whole
    // and FR-55's own record.
    r.record(
        "intent",
        "int-wh0ee2",
        "The whole PRD",
        PRD,
        "supersedes = [\"int-wh0ee1\"]\n",
    );
    r.record(
        "intent",
        "int-anch0s",
        "Refund rules",
        &format!("{PRD}@FR-56: Refunds"),
        "supersedes = [\"int-anch0r\"]\n",
    );
    r.commit("restate the rest");
    assert!(r.found(&["--all"]).is_empty());
    r.put(
        PRD,
        &prd("A refund is made within 14 days.", "CSV and JSON export."),
    );
    let f = r.found(&[]);
    assert_eq!(f.len(), 1, "{f:?}");
    let m = f[0]["msg"].as_str().unwrap();
    assert!(m.contains(IDS[0]) && m.contains("int-wh0ee2"), "{m}");
    assert!(
        !m.contains("int-fr56bb") && !m.contains("int-anch0s"),
        "{m}"
    );
}

const SPEC: &str = "docs/spec.md";

fn spec(login: &str, logout: &str, csharp: &str) -> String {
    format!(
        "# Spec\n\n### FR-1: Login\n\n{login}\n\n    ### FR-2: Logout\n    (an example, indented as code)\n\n```text\n~~~\n### FR-2: Logout\n```\n\n### FR-2: Logout\n\n{logout}\n\n## Learn C#\n\n{csharp}\n"
    )
}

/// int-xenp4z#ac2, int-xenp4z#ac3: code blocks hold no headings, a closing
/// `#` belongs to the title, `./` is the same file; a missing anchor, a
/// symlink and a code file get no finding.
#[test]
fn ref_near_misses_get_no_finding() {
    let r = Repo::new("ref-drift-near");
    r.put(
        SPEC,
        &spec("Users log in.", "Users log out.", "The C# part."),
    );
    r.put("src/app.rs", "fn main() {}\n");
    r.record(
        "intent",
        "int-dt0aaa",
        "FR-2: Logout",
        &format!("./{SPEC}"),
        "",
    );
    r.record("intent", "int-csharp", "Learn C#", SPEC, "");
    r.record(
        "intent",
        "int-anch0m",
        "Anything",
        &format!("{SPEC}@No Such Heading"),
        "",
    );
    r.record("intent", "int-c0de0a", "The app", "src/app.rs", "");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("spec.md", r.root().join("docs/link.md")).unwrap();
        r.record(
            "intent",
            "int-sym11n",
            "The spec by a link",
            "docs/link.md",
            "",
        );
    }
    r.commit("records");

    // FR-1 and the code change: nothing any of them restates.
    r.put(
        SPEC,
        &spec("Users log in with a key.", "Users log out.", "The C# part."),
    );
    r.put("src/app.rs", "fn main() { run() }\n");
    assert!(r.found(&[]).is_empty());
    r.commit("login with a key");
    assert!(r.found(&["--all"]).is_empty(), "{:?}", r.found(&["--all"]));

    // FR-2 and the C# section: each record, by its own section.
    r.put(
        SPEC,
        &spec(
            "Users log in with a key.",
            "Users log out at once.",
            "The C# part.",
        ),
    );
    let f = r.found(&[]);
    assert_eq!(f.len(), 1, "{f:?}");
    let ids = [
        "int-dt0aaa",
        "int-csharp",
        "int-anch0m",
        "int-c0de0a",
        "int-sym11n",
    ];
    assert_eq!(named(&f[0], &ids), ["int-dt0aaa"]);
    r.put(
        SPEC,
        &spec(
            "Users log in with a key.",
            "Users log out.",
            "The C# part, now longer.",
        ),
    );
    assert_eq!(named(&r.found(&[])[0], &ids), ["int-csharp"]);
}
