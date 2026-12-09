//! The record format is defined by `ktesio_model::Meta` and `validate`, and
//! documented in docs/content/docs/records.md. Keep the page, the MCP
//! `record` schema and the code naming the same fields, kinds and links.

use std::collections::BTreeSet;

use ktesio_model::{Kind, Meta, RELS};

/// Every front matter key, as it is written to disk. Building `Meta` by
/// hand makes a new field a compile error here until it is listed.
fn meta_keys() -> BTreeSet<String> {
    let m = Meta {
        id: "dec-aaaaaa".into(),
        kind: Kind::Decision,
        title: "t".into(),
        created: "x".into(),
        links: vec!["x".into()],
        supersedes: vec!["x".into()],
        paths: vec!["x".into()],
        tags: vec!["x".into()],
        subject: "x".into(),
        source: "x".into(),
        tracker: "x".into(),
        check: "x".into(),
        severity: "x".into(),
        confidence: Some(0.5),
        leash: Some(1),
    };
    let v = serde_json::to_value(&m).unwrap();
    v.as_object().unwrap().keys().cloned().collect()
}

fn records_page() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/content/docs/records.md"
    );
    std::fs::read_to_string(path).expect("docs/content/docs/records.md")
}

/// int-m5qfma#ac4: the docs pages these tests read survive the docs
/// restructure (run with `--test update --test release --test budgets`).
#[test]
fn records_page_documents_every_field_kind_and_link() {
    let page = records_page();
    for k in meta_keys() {
        assert!(
            page.contains(&format!("| `{k}` |")),
            "records.md: no row for field `{k}`"
        );
    }
    for k in Kind::ALL {
        let row = format!("| {} | `{}` | `{}/` |", k.as_str(), k.prefix(), k.dir());
        assert!(page.contains(&row), "records.md: no row {row}");
    }
    for rel in RELS {
        assert!(
            page.contains(&format!("| `{rel}` |")),
            "records.md: no row for link `{rel}`"
        );
    }
}

#[test]
fn mcp_record_schema_takes_every_writable_field() {
    let tools = ktesio_mcp::tools();
    let record = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "record")
        .expect("record tool");
    let schema = &record["inputSchema"]["properties"];
    let got: BTreeSet<String> = schema.as_object().unwrap().keys().cloned().collect();
    // `id` and `created` are assigned by `record`; the body is not front matter.
    let mut want = meta_keys();
    want.remove("id");
    want.remove("created");
    want.insert("body".into());
    // An instruction to `record`, not a field: take nothing from the
    // superseded records (int-98a8pj#ac2).
    want.insert("fresh".into());
    assert_eq!(got, want, "record tool schema vs Meta");
    let kinds: Vec<&str> = schema["kind"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let all: Vec<&str> = Kind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(kinds, all, "record tool kind enum vs Kind::ALL");
}
