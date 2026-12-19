//! File support comes from independent records, without changing explicit scope.
use ktesio_context::{PackArgs, PackOut, pack};
use ktesio_model::{Config, Repo};
use ktesio_store::Store;
use std::{fs, path::PathBuf};

struct Tree(PathBuf);
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Tree {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(ktesio_model::new_id("retrieval"));
        fs::create_dir(&dir).unwrap();
        for folder in ["src", ".ktesio/decisions", ".ktesio/controls"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(dir.join("ktesio.toml"), "[index]\nmodel='off'\n").unwrap();
        for i in 0..6 {
            fs::write(
                dir.join(format!("src/file{i}.rs")),
                format!("/// Reprice invoice charges.\npub fn invoice_{i}() {{}}\n"),
            )
            .unwrap();
        }
        for name in ["ledger", "limits", "tax", "noise"] {
            fs::write(
                dir.join(format!("src/{name}.rs")),
                format!("pub fn {name}() {{}}\n"),
            )
            .unwrap();
        }
        Self(dir)
    }
    fn record(&self, id: &str, paths: &[&str], kind: &str) {
        let check = if kind == "control" {
            "check = \"test -d src\"\nseverity = \"error\"\n"
        } else {
            ""
        };
        fs::write(self.0.join(format!(".ktesio/{kind}s/{id}.md")),
    format!("+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"Reprice invoice charges {id}\"\npaths = {paths:?}\n{check}+++\n\nReprice invoice charges.\n")).unwrap();
    }
    fn query(&self, files: Vec<String>, tier: &str) -> PackOut {
        let mut store = Store::open(&self.0).unwrap();
        let cfg = Config::load(&self.0).unwrap();
        pack(
            &Repo::new(&self.0),
            &cfg,
            &mut store,
            PackArgs {
                task: "Reprice invoice charges".into(),
                files,
                tier: Some(tier.into()),
                ..Default::default()
            },
        )
        .unwrap()
    }
}

/// int-sdw7zv#ac1 int-sdw7zv#ac3 Strong symbol hits plus files corroborated by
/// several records. A repeated path in just one record gets no extra vote.
#[test]
fn corroboration_complements_code_hits() {
    let t = Tree::new();
    let before = t.query(vec![], "balanced");
    assert!(before.files.len() >= 4, "{before:?}");
    let related = ["src/ledger.rs", "src/limits.rs", "src/tax.rs"];
    t.record(
        "dec-aaaaaa",
        &["src/noise.rs", "src/noise.rs", "src/*.rs"],
        "decision",
    );
    t.record("dec-bbbbbb", &related, "decision");
    t.record("dec-cccccc", &related, "decision");
    let after = t.query(vec![], "balanced");
    assert_eq!(&after.files[..2], &before.files[..2]);
    assert_eq!(&after.files[2..5], &related);
    assert!(!after.files[..5].iter().any(|f| f == "src/noise.rs"));
    assert_eq!(after.files, t.query(vec![], "balanced").files);
}

/// int-sdw7zv#ac2 Do not drop a rule for a displaced seed, override a named
/// file or exceed a tier when a record adds files.
#[test]
fn named_files_and_previous_controls_survive() {
    let t = Tree::new();
    let before = t.query(vec![], "balanced");
    let original = &before.files[3];
    t.record("ctl-aaaaaa", &[original], "control");
    for id in ["dec-aaaaaa", "dec-bbbbbb"] {
        t.record(
            id,
            &["src/ledger.rs", "src/limits.rs", "src/tax.rs"],
            "decision",
        );
    }
    for tier in ["fast", "balanced", "deep"] {
        let after = t.query(vec![], tier);
        assert!(after.tokens <= after.budget);
        assert!(after.pack.contains("ctl-aaaaaa"), "{}", after.pack);
        let scoped = t.query(vec!["src/noise.rs".into()], tier);
        assert_eq!(scoped.files[0], "src/noise.rs");
        assert!(!scoped.files.iter().any(|f| f == "src/ledger.rs"));
    }
}
