//! Two independent records can resolve a near tie, regardless of record kind.
mod tiny_model;
use ktesio_context::recall_text;
use ktesio_embed::Vector;
use ktesio_store::{Store, rusqlite::params};
use std::fs;

struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// int-d5tzpn#ac1 int-d5tzpn#ac2 int-d5tzpn#ac3 Split the votes of full text and
/// embeddings between a decision and an intent. Only the intent is cited twice.
#[test]
fn agreement_in_the_hit_list_breaks_a_tie() {
    let dir = std::env::temp_dir().join(format!("ktesio-recall-agreement-{}", std::process::id()));
    let _cleanup = Cleanup(dir.clone());
    let model_dir = dir.join("model");
    tiny_model::tiny_model(&model_dir);
    let model = ktesio_embed::open(model_dir.to_str().unwrap(), false).unwrap();
    let store = Store::open(&dir).unwrap();
    let conn = &store.conn;
    let vec = Vector::quantize(&model.embed("config").unwrap());
    conn.execute("INSERT INTO emb(h,v) VALUES(1,?1)", params![vec])
        .unwrap();
    for (rid, id, kind, head, body, links) in [
        (1, "dec-aaaaaa", "decision", "notes", "config", "[]"),
        (2, "int-bbbbbb", "intent", "config", "notes", "[]"),
        (
            3,
            "dec-cccccc",
            "decision",
            "files",
            "config for parsing this folder and its files",
            r#"["implements:int-bbbbbb","touches:int-bbbbbb"]"#,
        ),
        (
            4,
            "dec-dddddd",
            "decision",
            "export",
            "config for exporting a row to a file",
            "[]",
        ),
    ] {
        conn.execute("INSERT INTO recs(rid,id,kind,title,body,paths,tags,links,active,hash,eh) VALUES(?1,?2,?3,?4,?5,'[]','[]',?6,1,?1,1)",params![rid,id,kind,head,body,links]).unwrap();
        conn.execute(
            "INSERT INTO rec_fts(rowid,head,words) VALUES(?1,?2,?3)",
            params![rid, head, body],
        )
        .unwrap();
    }
    let query = |k| recall_text(&store, Some(&model), "config", k).unwrap();
    let base = query(4);
    assert_eq!(
        &base[..2],
        ["dec-aaaaaa", "int-bbbbbb"],
        "one source has only one vote"
    );
    let off = recall_text(&store, None, "config", 4).unwrap();
    conn.execute(
        r#"UPDATE recs SET links='["implements:int-bbbbbb"]' WHERE rid=4"#,
        [],
    )
    .unwrap();
    let got = query(4);
    assert_eq!(got[0], "int-bbbbbb");
    assert_eq!(query(1), &got[..1]);
    assert_eq!(&got[2..], &base[2..]);
    assert_eq!(recall_text(&store, None, "config", 4).unwrap(), off);
    conn.execute("UPDATE recs SET active=0 WHERE rid=4", [])
        .unwrap();
    assert_eq!(query(1), ["dec-aaaaaa"]);
}
