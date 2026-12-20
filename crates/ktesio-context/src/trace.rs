//! Offline diagnostics for scripts/recall_trace.py. Only compiled in the unit test binary.
use super::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;

fn position(list: &[i64], id: i64) -> Option<usize> {
    list.iter().position(|&x| x == id).map(|p| p + 1)
}

fn vote(rank: Option<usize>) -> f64 {
    rank.filter(|&k| k <= REC_DEPTH)
        .map_or(0., |k| 1. / (RRF_K + k as f64))
}

// Retain rejected scores too, without changing the production top-k implementation.
fn scores(store: &Store, vector: &[u8]) -> Result<Vec<(f32, i64)>> {
    let mut st = store
        .conn
        .prepare("SELECT v, rid FROM recs JOIN emb ON eh=h WHERE active=1")
        .map_err(st_err)?;
    let mut rows = st
        .query_map([], |r| {
            let v: Vec<u8> = r.get(0)?;
            Ok((Vector::dot(vector, &v), r.get(1)?))
        })
        .map_err(st_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(st_err)?;
    rows.sort_by(cmp_hit);
    Ok(rows)
}

fn explain(store: &Store, model: Option<&Model>, text: &str, expected: &[String]) -> Result<Value> {
    let mut st = store
        .conn
        .prepare("SELECT rid,id,active FROM recs")
        .map_err(st_err)?;
    let records = st
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, bool>(2)?),
            ))
        })
        .map_err(st_err)?
        .collect::<std::result::Result<BTreeMap<_, _>, _>>()
        .map_err(st_err)?;
    let words = content_words(text);
    let query = if words.is_empty() { text } else { &words };
    let mut raw = vec![];
    let mut semantic = vec![];
    if let Some(v) = model.and_then(|m| m.embed(query)) {
        let q = Vector::quantize(&v);
        raw = scores(store, &q)?;
        semantic = vsearch(store, RECORD_VECTORS, &q, REC_DEPTH, RECORD_BAND)?;
    }
    let lexical: Vec<_> = match fts_query(&without_questions(text), 16) {
        Some(q) => fts_records(store, &q, records.len())?
            .into_iter()
            .map(|h| h.0)
            .collect(),
        None => vec![],
    };
    let top = raw.first().map(|s| s.0);
    let first = lexical.iter().take(REC_DEPTH).copied().collect();
    let mut fused = rrf(&[first, semantic.clone()]);
    fused.retain(|(id, _)| records[id].1);
    let before = fused.first().map(|h| h.0);
    if !semantic.is_empty() && !lexical.is_empty() {
        corroborate(store, &mut fused)?;
    }
    let order = search_records(store, model, text, 2 * REC_DEPTH + 10)?;
    let fixed: Vec<_> = fused.iter().map(|h| h.0).collect();
    assert!(order.starts_with(&fixed), "fusion drift for {text}");
    assert_eq!(order.iter().collect::<HashSet<_>>().len(), order.len());
    for k in [1, 5, 10, REC_DEPTH] {
        assert_eq!(
            search_records(store, model, text, k)?,
            order[..k.min(order.len())]
        );
    }
    let mut rows = Vec::new();
    for (&rid, (id, active)) in &records {
        let bm = position(&lexical, rid);
        let sem = position(&semantic, rid);
        let rank = position(&fixed, rid);
        if !expected.contains(id) && rank.is_none() && bm.is_none_or(|k| k > REC_DEPTH) {
            continue;
        }
        let score = raw.iter().position(|h| h.1 == rid);
        let cosine = score.map(|p| raw[p].0);
        let rejected = match (cosine, top) {
            (Some(x), _) if x <= VECTOR_MIN => Some("minimum"),
            (Some(x), Some(best)) if x < best - RECORD_BAND => Some("band"),
            (Some(_), _) if sem.is_none() => Some("depth"),
            _ => None,
        };
        let tied = rank.is_some_and(|k| {
            fused
                .iter()
                .any(|&(other, x)| other != rid && x == fused[k - 1].1)
        });
        rows.push(
            json!({"id":id,"rid":rid,"active":active,"bm25":bm,"raw_semantic":score.map(|p|p+1),
            "cosine":cosine,"rejected":rejected,"semantic":sem,"text_vote":vote(bm),
            "semantic_vote":vote(sem),"fixed_rank":rank,"tied":tied}),
        );
    }
    Ok(
        json!({"query":text,"expected":expected,"best":top,"candidates":rows,
        "link_swap":before!=fixed.first().copied(),
        "order":order.iter().map(|id| &records[id].0).collect::<Vec<_>>()}),
    )
}

// int-c7c2tr#ac1
#[test]
fn trace_retains_inactive_text_positions_and_checks_the_tail() -> Result<()> {
    let s = Store::memory()?;
    for id in 1..=60 {
        s.conn
            .execute(
                "INSERT INTO recs VALUES(?1,?2,'decision','word','','[]','[]','[]',?3,0,NULL)",
                params![id, format!("dec-{id:06}"), id > 1],
            )
            .map_err(st_err)?;
        s.conn
            .execute(
                "INSERT INTO rec_fts(rowid,head,words) VALUES(?1,'word','')",
                [id],
            )
            .map_err(st_err)?;
    }
    let row = explain(&s, None, "word", &["dec-000060".into()])?;
    assert_eq!(row["candidates"][0]["active"], false);
    assert_eq!(row["candidates"][1]["bm25"], 2);
    assert_eq!(row["candidates"][1]["fixed_rank"], 1);
    assert_eq!(row["candidates"][REC_DEPTH]["bm25"], 60);
    assert_eq!(row["candidates"][REC_DEPTH]["text_vote"], 0.);
    assert_eq!(row["order"][REC_DEPTH - 1], "dec-000023");
    Ok(())
}

#[test]
#[ignore = "scripts/recall_trace.py supplies a synced disposable repository"]
fn trace_index() {
    let var = |key| std::env::var(key).unwrap();
    let root = var("KTB_TRACE_ROOT");
    let store = Store::open(Path::new(&root)).unwrap();
    let spec = var("KTB_TRACE_MODEL");
    let model = (spec != "off").then(|| ktesio_embed::open(&spec, false).unwrap());
    let queries: Vec<(String, Vec<String>)> =
        serde_json::from_slice(&std::fs::read(var("KTB_TRACE_INPUT")).unwrap()).unwrap();
    let mut output =
        std::io::BufWriter::new(std::fs::File::create(var("KTB_TRACE_OUTPUT")).unwrap());
    for (q, ids) in queries {
        let row = explain(&store, model.as_ref(), &q, &ids).unwrap();
        writeln!(output, "{row}").unwrap();
    }
    output.flush().unwrap();
}
