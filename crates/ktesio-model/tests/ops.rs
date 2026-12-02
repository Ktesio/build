//! `status`, `recall` and `record` through the crate's public API, plus the
//! record file format rules they enforce.

use std::fs;
use std::path::PathBuf;

use ktesio_model::{
    Config, Error, KTESIO_DIR, Kind, Meta, RecallArgs, RecordArgs, Repo, StatusArgs, parse, recall,
    record, render, status, valid_id, validate,
};

/// A temp repo with a `.ktesio/` folder, unique per test and process.
struct Tmp(Repo);

impl Tmp {
    fn new(name: &str) -> Tmp {
        let d: PathBuf =
            std::env::temp_dir().join(format!("ktesio-model-ops-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(KTESIO_DIR)).unwrap();
        Tmp(Repo::new(d))
    }
    fn repo(&self) -> &Repo {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0.root);
    }
}

fn args(kind: Kind, title: &str) -> RecordArgs {
    RecordArgs {
        kind,
        title: title.into(),
        body: format!("{title} body"),
        ..Default::default()
    }
}

fn rec(repo: &Repo, a: RecordArgs) -> String {
    record(repo, a).unwrap().id
}

fn usage(r: ktesio_model::Result<impl std::fmt::Debug>) -> String {
    match r {
        Err(Error::Usage(m)) => m,
        other => panic!("expected a usage error, got {other:?}"),
    }
}

fn ids(out: &ktesio_model::RecallOut) -> Vec<&str> {
    out.records.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn record_each_kind_with_links_and_fields() {
    let t = Tmp::new("kinds");
    let repo = t.repo();
    let int = rec(repo, args(Kind::Intent, "Export orders"));
    let dec = rec(
        repo,
        RecordArgs {
            links: vec![format!("implements:{int}")],
            paths: vec!["src/export".into()],
            tags: vec!["public-api".into()],
            subject: "  export-format  ".into(),
            ..args(Kind::Decision, "Export is CSV")
        },
    );
    let asm = rec(
        repo,
        RecordArgs {
            confidence: Some(0.7),
            leash: Some(3),
            links: vec![format!("depends_on:{dec}")],
            ..args(Kind::Assumption, "Files stay under 10 MB")
        },
    );
    let ctl = rec(
        repo,
        RecordArgs {
            check: "true".into(),
            severity: "warn".into(),
            ..args(Kind::Control, "No TODO in src")
        },
    );
    let con = rec(repo, args(Kind::Contract, "Export API"));
    let qst = rec(repo, args(Kind::Question, "Which locales?"));
    let les = rec(repo, args(Kind::Lesson, "Check the encoding"));

    for (id, k) in [
        (&int, Kind::Intent),
        (&dec, Kind::Decision),
        (&asm, Kind::Assumption),
        (&ctl, Kind::Control),
        (&con, Kind::Contract),
        (&qst, Kind::Question),
        (&les, Kind::Lesson),
    ] {
        assert!(id.starts_with(k.prefix()) && valid_id(id), "{id}");
        assert!(repo.kind_dir(k).join(format!("{id}.md")).is_file());
    }

    let got = repo.get(&dec).unwrap().unwrap();
    assert_eq!(got.meta.links, [format!("implements:{int}")]);
    assert_eq!(got.meta.subject, "export-format");
    assert_eq!(got.meta.paths, ["src/export"]);
    let a = repo.get(&asm).unwrap().unwrap();
    assert_eq!((a.meta.confidence, a.meta.leash), (Some(0.7), Some(3)));
    let c = repo.get(&ctl).unwrap().unwrap();
    assert_eq!(
        (c.meta.check.as_str(), c.meta.severity.as_str()),
        ("true", "warn")
    );

    // Superseding writes a new record that names the old one.
    let dec2 = record(
        repo,
        RecordArgs {
            supersedes: vec![dec.clone()],
            ..args(Kind::Decision, "Export is CSV")
        },
    )
    .unwrap();
    assert!(!dec2.existing && dec2.id != dec);
    assert_eq!(
        repo.get(&dec2.id).unwrap().unwrap().meta.supersedes,
        std::slice::from_ref(&dec)
    );

    // Status counts open assumptions and questions.
    let s = status(repo, &Config::default(), None, StatusArgs::default()).unwrap();
    assert_eq!((s.open.assumptions, s.open.questions), (1, 1));
    assert_eq!(s.findings, 0);
}

#[test]
fn record_validation_errors() {
    let t = Tmp::new("invalid");
    let repo = t.repo();
    let cases: Vec<(RecordArgs, &str)> = vec![
        (
            RecordArgs {
                links: vec!["blocks:int-aaaaaa".into()],
                ..args(Kind::Decision, "Bad rel")
            },
            "unknown relation \"blocks\"",
        ),
        (
            RecordArgs {
                links: vec!["blocks".into()],
                ..args(Kind::Decision, "Bad link")
            },
            "must be rel:id",
        ),
        (
            RecordArgs {
                supersedes: vec!["nope".into()],
                ..args(Kind::Decision, "Bad supersedes")
            },
            "is not another record id",
        ),
        (
            RecordArgs {
                paths: vec!["../out".into()],
                ..args(Kind::Decision, "Bad path")
            },
            "must be repo-relative",
        ),
        (
            RecordArgs {
                tags: vec!["Bad Tag".into()],
                ..args(Kind::Decision, "Bad tag")
            },
            "must be [a-z0-9-]",
        ),
        (
            RecordArgs {
                check: "true".into(),
                severity: "fatal".into(),
                ..args(Kind::Control, "Bad severity")
            },
            "severity must be error or warn",
        ),
        (
            RecordArgs {
                check: "true".into(),
                ..args(Kind::Decision, "Check on a decision")
            },
            "for controls only",
        ),
        (
            args(Kind::Assumption, "No leash"),
            "assumption needs confidence",
        ),
        (
            RecordArgs {
                confidence: Some(1.5),
                leash: Some(1),
                ..args(Kind::Assumption, "Confidence over one")
            },
            "assumption needs confidence",
        ),
        (
            RecordArgs {
                leash: Some(2),
                ..args(Kind::Decision, "Leash on a decision")
            },
            "for assumptions only",
        ),
        (args(Kind::Decision, "   "), "title must be one line"),
        (
            RecordArgs {
                body: "x".repeat(9000),
                ..args(Kind::Lesson, "Huge body")
            },
            "body over",
        ),
        (
            RecordArgs {
                links: vec!["depends_on:int-aaaaaa".into()],
                ..args(Kind::Decision, "Unknown link")
            },
            "unknown record int-aaaaaa",
        ),
    ];
    for (a, want) in cases {
        let m = usage(record(repo, a));
        assert!(m.contains(want), "{m:?} lacks {want:?}");
    }
    // Nothing was written.
    let (all, bad) = repo.load(&Kind::ALL).unwrap();
    assert!(all.is_empty() && bad.is_empty());
}

#[test]
fn record_needs_a_ktesio_folder() {
    let t = Tmp::new("nodir");
    fs::remove_dir_all(t.repo().root.join(KTESIO_DIR)).unwrap();
    let r = record(t.repo(), args(Kind::Decision, "x"));
    match r {
        Err(e @ Error::Env(_)) => {
            assert!(e.msg().contains("ktb init"));
            assert_eq!(e.exit_code(), 3);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn long_title_moves_into_the_body() {
    let t = Tmp::new("long");
    let repo = t.repo();
    let title = format!("{} tail words here", "word ".repeat(30).trim());
    let out = record(repo, args(Kind::Lesson, &title)).unwrap();
    assert!(out.moved > 0 && !out.existing);
    let r = repo.get(&out.id).unwrap().unwrap();
    assert!(r.meta.title.ends_with("...") && r.meta.title.len() <= 120);
    assert!(r.body.starts_with("...") && r.body.contains("tail words here"));
    // The same long title again is found, not written twice.
    let again = record(repo, args(Kind::Lesson, &title)).unwrap();
    assert!(again.existing && again.id == out.id && again.moved == 0);

    // A title that moves into a full body and puts it over the limit fails.
    let m = usage(record(
        repo,
        RecordArgs {
            body: "y".repeat(8150),
            ..args(Kind::Lesson, &format!("{} more", "z".repeat(200)))
        },
    ));
    assert!(m.contains("moved into the body"), "{m}");

    // A second title line opens the body too.
    let two = record(repo, args(Kind::Lesson, "First line\nsecond line")).unwrap();
    let r = repo.get(&two.id).unwrap().unwrap();
    assert_eq!(r.meta.title, "First line");
    assert!(r.body.starts_with("second line"));
}

#[test]
fn status_tiers_synced_and_invalid() {
    let t = Tmp::new("status");
    let repo = t.repo();
    let cfg = Config::parse(
        "[tiers.claude]\n\
         fast = { model = \"haiku\", effort = \"low\" }\n\
         balanced = { model = \"sonnet\", effort = \"medium\" }\n\
         deep = { model = \"opus\", effort = \"high\" }\n\
         [tiers.codex]\n\
         fast = { model = \"default\", effort = \"low\" }\n\
         balanced = { model = \"default\", effort = \"medium\" }\n\
         deep = { model = \"default\", effort = \"high\" }\n",
    )
    .unwrap();
    let s = status(repo, &cfg, Some("claude"), StatusArgs::default()).unwrap();
    assert_eq!(s.host.as_deref(), Some("claude"));
    assert_eq!(s.tiers.keys().collect::<Vec<_>>(), ["claude"]);
    assert_eq!(s.tiers["claude"].deep.model, "opus");
    assert!(s.synced.is_none());

    let s = status(repo, &cfg, Some("zcode"), StatusArgs::default()).unwrap();
    assert_eq!(s.tiers.len(), 2, "unknown host shows every tier map");

    fs::create_dir_all(repo.root.join(".ktesio/cache")).unwrap();
    fs::write(repo.root.join(".ktesio/cache/synced"), "abc123\n").unwrap();
    fs::create_dir_all(repo.kind_dir(Kind::Decision)).unwrap();
    fs::write(repo.kind_dir(Kind::Decision).join("dec-broken.md"), "nope").unwrap();
    let s = status(repo, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(s.synced.as_deref(), Some("abc123"));
    assert_eq!(s.findings, 1);
    assert!(s.invalid[0].contains("dec-broken.md"), "{:?}", s.invalid);
    let json = serde_json::to_value(&s).unwrap();
    assert!(json.get("next").is_some() && json.get("skills").is_none());

    let s = status(
        repo,
        &cfg,
        None,
        StatusArgs {
            left: true,
            skills: Some("run ktb update".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.left.is_some());
    assert_eq!(s.skills.as_deref(), Some("run ktb update"));
}

#[test]
fn recall_by_kind_ids_and_full() {
    let t = Tmp::new("recall");
    let repo = t.repo();
    let long = format!("{} end", "é".repeat(100));
    let d = rec(
        repo,
        RecordArgs {
            body: format!("\n\n  {long}\nsecond"),
            tags: vec!["money".into()],
            ..args(Kind::Decision, "Prices in cents")
        },
    );
    let l = rec(repo, args(Kind::Lesson, "Round once"));

    let out = recall(
        repo,
        RecallArgs {
            kind: Some(Kind::Decision),
            ..Default::default()
        },
        2000,
    )
    .unwrap();
    assert_eq!(ids(&out), [d.as_str()]);
    let line = out.records[0].line.as_deref().unwrap();
    assert!(line.ends_with("...") && line.len() <= 120, "{line}");
    assert!(out.records[0].body.is_none() && out.records[0].tags.is_empty());

    let out = recall(
        repo,
        RecallArgs {
            ids: vec![l.clone(), d.clone(), "les-zzzzzz".into()],
            full: true,
            ..Default::default()
        },
        2000,
    )
    .unwrap();
    assert_eq!(ids(&out), [l.as_str(), d.as_str()]);
    assert_eq!(out.missing, ["les-zzzzzz"]);
    assert_eq!(out.records[1].tags, ["money"]);
    assert!(out.records[1].body.as_deref().unwrap().contains("second"));
    assert!(out.records[1].line.is_none());

    // The reply budget keeps at least one record and counts the rest.
    let out = recall(repo, RecallArgs::default(), 1).unwrap();
    assert_eq!((out.records.len(), out.more), (1, 1));
}

#[test]
fn recall_walks_links_by_edge_and_depth() {
    let t = Tmp::new("walk");
    let repo = t.repo();
    let int = rec(repo, args(Kind::Intent, "Goal"));
    let dec = rec(
        repo,
        RecordArgs {
            links: vec![format!("implements:{int}")],
            ..args(Kind::Decision, "How")
        },
    );
    let ctl = rec(
        repo,
        RecordArgs {
            links: vec![format!("verified_by:{dec}")],
            check: "true".into(),
            severity: "error".into(),
            ..args(Kind::Control, "Proof")
        },
    );
    let dec2 = rec(
        repo,
        RecordArgs {
            supersedes: vec![dec.clone()],
            ..args(Kind::Decision, "How, again")
        },
    );
    let lone = rec(repo, args(Kind::Lesson, "Unrelated"));

    let walk = |edge: Option<&str>, depth: Option<u32>| {
        let out = recall(
            repo,
            RecallArgs {
                from: Some(int.clone()),
                edge: edge.map(str::to_string),
                depth,
                ..Default::default()
            },
            4000,
        )
        .unwrap();
        out.records.iter().map(|r| r.id.clone()).collect::<Vec<_>>()
    };

    // Default depth 2: the intent, its decision, then what links the decision.
    let two = walk(None, None);
    assert_eq!(two[0], int);
    assert_eq!(two[1], dec);
    let mut tail = two[2..].to_vec();
    tail.sort();
    let mut want = vec![ctl.clone(), dec2.clone()];
    want.sort();
    assert_eq!(tail, want);
    assert!(!two.contains(&lone));

    assert_eq!(walk(None, Some(1)), [int.clone(), dec.clone()]);
    assert_eq!(
        walk(Some("implements"), Some(4)),
        [int.clone(), dec.clone()]
    );
    assert_eq!(walk(Some("touches"), None), std::slice::from_ref(&int));

    // A superseded record reached by walking is marked.
    let out = recall(
        repo,
        RecallArgs {
            from: Some(dec2.clone()),
            edge: Some("supersedes".into()),
            ..Default::default()
        },
        4000,
    )
    .unwrap();
    assert_eq!(ids(&out), [dec2.as_str(), dec.as_str()]);
    assert!(out.records[1].superseded && !out.records[0].superseded);

    let m = usage(recall(
        repo,
        RecallArgs {
            from: Some("dec-zzzzzz".into()),
            ..Default::default()
        },
        4000,
    ));
    assert!(m.contains("unknown record dec-zzzzzz"));
}

#[test]
fn recall_text_args_are_accepted() {
    let t = Tmp::new("text");
    let repo = t.repo();
    let d = rec(repo, args(Kind::Decision, "Use UTC"));
    // Text is resolved to ids by the index; here the caller passed both.
    let a: RecallArgs =
        serde_json::from_value(serde_json::json!({"text": "utc", "ids": [d]})).unwrap();
    assert_eq!(a.text.as_deref(), Some("utc"));
    let out = recall(repo, a, 2000).unwrap();
    assert_eq!(out.records.len(), 1);
    // Unknown fields are refused.
    assert!(serde_json::from_value::<RecallArgs>(serde_json::json!({"nope": 1})).is_err());
}

fn meta(id: &str, kind: Kind) -> Meta {
    Meta {
        id: id.into(),
        kind,
        title: "T".into(),
        created: String::new(),
        links: vec![],
        supersedes: vec![],
        paths: vec![],
        tags: vec![],
        subject: String::new(),
        source: String::new(),
        tracker: String::new(),
        check: String::new(),
        severity: String::new(),
        confidence: None,
        leash: None,
    }
}

#[test]
fn file_format_parse_render_validate() {
    let m = meta("dec-abcdef", Kind::Decision);
    let text = render(&m, "  Body text  ");
    let (back, body) = parse(&text).unwrap();
    assert_eq!((back, body.as_str()), (m.clone(), "Body text"));
    assert!(!render(&m, "").contains("\n\n"));
    // CRLF files are read the same.
    let (crlf, _) = parse(&text.replace('\n', "\r\n")).unwrap();
    assert_eq!(crlf.id, "dec-abcdef");

    for (bad, want) in [
        ("no front matter", "missing +++"),
        ("+++\nid = \"x\"\n", "unclosed"),
        ("+++\nid = \"x\"\n+++junk\n", "must close with a +++ line"),
        ("+++\nid = 3\n+++\n", ""),
    ] {
        let m = usage(parse(bad));
        assert!(m.contains(want), "{bad:?}: {m}");
    }

    let mut wrong = meta("dec-abcdef", Kind::Lesson);
    assert!(usage(validate(&wrong, "")).contains("id must be les-"));
    wrong = meta("dec-abcdef", Kind::Decision);
    wrong.title = "x".repeat(130);
    assert!(usage(validate(&wrong, "")).contains("10 over the 120 allowed"));
    wrong.title = "a\nb".into();
    assert!(usage(validate(&wrong, "")).contains("one line"));
    wrong = meta("dec-abcdef", Kind::Decision);
    wrong.supersedes = vec!["dec-abcdef".into()];
    assert!(usage(validate(&wrong, "")).contains("not another record id"));
    assert!(!valid_id("dec_abcdef") && !valid_id("xyz-abcdef") && !valid_id("dec-abc"));
}

#[test]
fn repo_load_get_and_discover() {
    let t = Tmp::new("load");
    let repo = t.repo();
    let d = rec(repo, args(Kind::Decision, "Kept"));
    let dir = repo.kind_dir(Kind::Decision);
    // A file whose id does not match its name, a non-Markdown file, a bad id.
    fs::write(
        dir.join("dec-zzzzzz.md"),
        render(&meta("dec-yyyyyy", Kind::Decision), "b"),
    )
    .unwrap();
    fs::write(dir.join("notes.txt"), "ignored").unwrap();
    let (ok, bad) = repo.load(&[Kind::Decision, Kind::Lesson]).unwrap();
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].meta.id, d);
    assert_eq!(bad.len(), 1);
    assert!(bad[0].1.contains("does not match its file path"), "{bad:?}");

    assert!(repo.get("not-an-id").unwrap().is_none());
    assert!(repo.get("les-aaaaaa").unwrap().is_none());
    fs::write(dir.join("dec-xxxxxx.md"), "garbage").unwrap();
    assert!(usage(repo.get("dec-xxxxxx")).contains("dec-xxxxxx.md"));

    // discover walks up to ktesio.toml, and stops at a git root.
    fs::write(repo.root.join("ktesio.toml"), "").unwrap();
    let deep = repo.root.join("a/b");
    fs::create_dir_all(&deep).unwrap();
    assert_eq!(Repo::discover(&deep).unwrap().root, repo.root);
    fs::create_dir_all(repo.root.join("a/.git")).unwrap();
    let e = Repo::discover(&deep).unwrap_err();
    assert!(e.msg().contains("ktb init") && e.exit_code() == 3);
}
