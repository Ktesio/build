//! Models through the public API: model2vec folders written by hand in
//! each weight format, converted, loaded and used to embed text; the cache
//! folder rules and the fetch, run in a child process so their environment
//! never leaks into the other tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ktesio_embed::{
    MODEL_FILE, Model, Vector, convert_dir, fetch, model_dir, models_dir, open, split_ident,
};
use serde_json::{Value, json};

/// A temp folder unique to the test and the process, removed on drop.
struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("ktesio-embed-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A safetensors file from `(name, dtype, shape, bytes)`.
fn safetensors(ts: &[(&str, &str, Vec<usize>, Vec<u8>)]) -> Vec<u8> {
    let mut header = serde_json::Map::new();
    header.insert("__metadata__".into(), json!({"format": "pt"}));
    let mut data = Vec::new();
    for (name, dtype, shape, bytes) in ts {
        let b = data.len();
        data.extend_from_slice(bytes);
        header.insert(
            name.to_string(),
            json!({"dtype": dtype, "shape": shape, "data_offsets": [b, data.len()]}),
        );
    }
    let h = Value::Object(header).to_string();
    let mut out = (h.len() as u64).to_le_bytes().to_vec();
    out.extend_from_slice(h.as_bytes());
    out.extend_from_slice(&data);
    out
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn wordpiece(words: &[&str], lowercase: bool) -> Value {
    let vocab: serde_json::Map<String, Value> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.to_string(), json!(i)))
        .collect();
    json!({
        "normalizer": {"type": "BertNormalizer", "lowercase": lowercase},
        "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##", "vocab": vocab}
    })
}

fn write_model(dir: &Path, tok: &Value, st: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
    fs::write(dir.join("model.safetensors"), st).unwrap();
    fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
}

const WORDS: &[&str] = &[
    "[PAD]", "[UNK]", "parse", "config", "file", "##s", "export", "csv", "money", "pay", "##ment",
    "user", "login", "zero",
];

/// The WordPiece test model: row i is one-hot at i % 8 over a small ramp;
/// the `zero` row is all zeros.
fn tiny(dir: &Path) {
    let dim = 8;
    let mut v = Vec::new();
    for (i, w) in WORDS.iter().enumerate() {
        for d in 0..dim {
            v.push(if *w == "zero" {
                0.0
            } else if d == i % dim {
                1.0
            } else {
                0.05 * d as f32
            });
        }
    }
    let st = safetensors(&[("embeddings", "F32", vec![WORDS.len(), dim], f32s(&v))]);
    write_model(dir, &wordpiece(WORDS, true), &st);
}

fn approx(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02)
}

#[test]
fn open_converts_a_local_folder_once_and_embeds() {
    let t = Tmp::new("open");
    let dir = t.join("m");
    tiny(&dir);
    let spec = dir.to_str().unwrap();
    assert_eq!(
        model_dir(spec),
        Some(dir.clone()),
        "an absolute path is used as is"
    );
    let m = open(spec, false).unwrap();
    assert!(dir.join(MODEL_FILE).is_file());
    // int-p3rsze#ac4: the user's folder keeps its files.
    for f in ["model.safetensors", "tokenizer.json", "config.json"] {
        assert!(dir.join(f).is_file(), "{f} kept after converting in place");
    }
    // The second open loads the converted file.
    let again = open(spec, false).unwrap();
    assert_eq!(again.id, m.id);
    assert_eq!(m.dim(), 8);
    assert_eq!(m.tokens("Payments"), vec![9, 10, 5]);
    // Punctuation splits words; an unknown piece drops the whole word.
    assert_eq!(m.tokens("parse,config"), vec![2, 3]);
    assert_eq!(m.tokens("parseé config"), vec![3]);
    // Words over 100 chars are skipped; at most 512 tokens are kept.
    assert_eq!(m.tokens(&format!("{} parse", "s".repeat(101))), vec![2]);
    assert_eq!(m.tokens(&"parse ".repeat(600)).len(), 512);
    // Identifiers are split before lookup.
    assert_eq!(m.tokens("exportCsv"), vec![6, 7]);
    let a = Vector::quantize(&m.embed("parse config files").unwrap());
    let b = Vector::quantize(&m.embed("parseConfig").unwrap());
    let c = Vector::quantize(&m.embed("money payment").unwrap());
    assert!(Vector::dot(&a, &b) > Vector::dot(&a, &c));
    assert!((Vector::dot(&a, &a) - 1.0).abs() < 0.02);
    assert!(m.embed("qqq").is_none(), "no known token");
    assert!(m.embed("zero").is_none(), "a zero row has no direction");
    assert_eq!(Vector::dot(&a, &a[..6]), 0.0, "lengths differ");
    assert_eq!(Vector::dot(&a[..4], &a[..4]), 0.0, "no values");
    assert_eq!(Vector::quantize(&[0.0, 0.0])[4..], [0, 0]);
}

#[test]
fn convert_dir_into_another_folder_keeps_the_originals() {
    let t = Tmp::new("convert");
    let src = t.join("src");
    let dst = t.join("out/nested");
    tiny(&src);
    convert_dir(&src, &dst).unwrap();
    assert!(src.join("model.safetensors").is_file());
    assert!(src.join("tokenizer.json").is_file());
    assert!(!src.join(MODEL_FILE).exists());
    let m = Model::load(&dst).unwrap();
    assert_eq!(m.tokens("login user"), vec![12, 11]);
    // No stray temp file is left next to the model.
    let names: Vec<String> = fs::read_dir(&dst)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [MODEL_FILE]);
}

fn f16(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn unigram_f16_with_weights_and_a_mapping() {
    let t = Tmp::new("unigram");
    let dir = t.join("m");
    let pieces = ["<unk>", "▁parse", "▁config", "s", "▁pay", "ment"];
    let tok = json!({
        "normalizer": {"type": "Sequence", "normalizers": [{"type": "Nmt"}, {"type": "Lowercase"}]},
        "model": {
            "type": "Unigram",
            "unk_id": 0,
            "vocab": pieces.iter().map(|p| json!([p, -1.0])).collect::<Vec<_>>()
        }
    });
    // Four rows for six tokens. Row 1: 1.0, 0.5 and a subnormal; row 2: -2.0;
    // row 3: inf and NaN.
    let (one, half, sub, minus2, inf, nan) = (0x3c00, 0x3800, 0x0001, 0xc000, 0x7c00, 0x7e00);
    let mut rows = vec![0u16; 4 * 4];
    rows[0] = one;
    rows[4..7].copy_from_slice(&[one, half, sub]);
    rows[8] = minus2;
    rows[12..14].copy_from_slice(&[inf, nan]);
    let mapping: Vec<u8> = [0i64, 1, 2, 3, 1, 2]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let st = safetensors(&[
        ("embeddings", "F16", vec![4, 4], f16(&rows)),
        (
            "weights",
            "F32",
            vec![6],
            f32s(&[1.0, 2.0, 1.0, 1.0, 3.0, 1.0]),
        ),
        ("mapping", "I64", vec![6], mapping),
    ]);
    write_model(&dir, &tok, &st);
    let m = open(dir.to_str().unwrap(), false).unwrap();
    assert_eq!(m.dim(), 4);
    assert_eq!(m.tokens("Parse configs"), vec![1, 2, 3], "lowercased");
    assert_eq!(m.tokens("payment"), vec![4, 5]);
    // Unknown chars are skipped one at a time, and the unknown piece is dropped.
    assert_eq!(m.tokens("qs"), vec![3]);
    assert_eq!(m.tokens("zzz"), Vec::<u32>::new());
    // f16 decoding: [1.0, 0.5, ~0] normalized.
    let p = m.embed("parse").unwrap();
    assert!(approx(&p, &[0.893, 0.450, 0.0, 0.0]), "{p:?}");
    assert!(approx(&m.embed("config").unwrap(), &[-1.0, 0.0, 0.0, 0.0]));
    // `pay` shares row 1 with `parse`.
    assert!(approx(&m.embed("pay").unwrap(), &p));
    // Infinite and NaN weights give no usable vector.
    assert!(m.embed("s").is_none());
}

/// A two-word model whose embeddings come in `dtype`; row 0 is [1, 0],
/// row 1 is [0, 1].
fn two_words(dir: &Path, dtype: &str, bytes: Vec<u8>, extra: Option<(&str, &str, Vec<u8>)>) {
    let mut ts = vec![("embedding", dtype, vec![2usize, 2], bytes)];
    if let Some((n, d, b)) = extra {
        ts.push((n, d, vec![2], b));
    }
    write_model(
        dir,
        &wordpiece(&["alpha", "beta"], false),
        &safetensors(&ts),
    );
}

#[test]
fn bf16_f64_and_i8_weights_load_and_case_is_kept() {
    let t = Tmp::new("dtypes");
    let bf16: Vec<u8> = [0x3f80u16, 0, 0, 0x3f80]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let f64s: Vec<u8> = [1.0f64, 0.0, 0.0, 1.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let i8s: Vec<u8> = vec![100, 0, 0, 100];
    let i32map: Vec<u8> = [1i32, 0].iter().flat_map(|x| x.to_le_bytes()).collect();
    for (name, dtype, bytes, extra) in [
        ("bf16", "BF16", bf16, None),
        ("f64", "F64", f64s, None),
        ("i8", "I8", i8s.clone(), None),
        ("i32map", "I8", i8s, Some(("mapping", "I32", i32map))),
    ] {
        let dir = t.join(name);
        two_words(&dir, dtype, bytes, extra);
        let m = open(dir.to_str().unwrap(), false).unwrap();
        assert_eq!(m.tokens("alpha beta"), vec![0, 1], "{name}");
        assert!(m.tokens("Alpha").is_empty(), "{name}: no lowercasing");
        let a = m.embed("alpha").unwrap();
        let want: &[f32] = if name == "i32map" {
            &[0.0, 1.0]
        } else {
            &[1.0, 0.0]
        };
        assert!(approx(&a, want), "{name}: {a:?}");
    }
}

#[test]
fn bad_model_folders_are_errors() {
    let t = Tmp::new("bad");
    let ok_st = safetensors(&[("embeddings", "F32", vec![2, 2], f32s(&[1.0, 0.0, 0.0, 1.0]))]);
    let wp = wordpiece(&["alpha", "beta"], true);
    let mut header_too_long = 1000u64.to_le_bytes().to_vec();
    header_too_long.extend_from_slice(b"{}");
    let mut header_not_json = 2u64.to_le_bytes().to_vec();
    header_not_json.extend_from_slice(b"no");
    let mut out_of_range = 80u64.to_le_bytes().to_vec();
    let h = r#"{"embeddings":{"dtype":"F32","shape":[2,2],"data_offsets":[0,16]}}"#;
    let h = format!("{h:<80}");
    out_of_range.extend_from_slice(h.as_bytes());
    let cases: Vec<(&str, Value, Vec<u8>, &str)> = vec![
        (
            "bpe",
            json!({"model": {"type": "BPE", "vocab": {}}}),
            ok_st.clone(),
            "unsupported tokenizer Some(\"BPE\")",
        ),
        (
            "wp-novocab",
            json!({"model": {"type": "WordPiece"}}),
            ok_st.clone(),
            "tokenizer.json: no vocab",
        ),
        (
            "uni-novocab",
            json!({"model": {"type": "Unigram", "vocab": {}}}),
            ok_st.clone(),
            "tokenizer.json: no vocab",
        ),
        ("short", wp.clone(), vec![1, 2, 3], "safetensors: too short"),
        (
            "header",
            wp.clone(),
            header_too_long,
            "safetensors: bad header",
        ),
        ("json", wp.clone(), header_not_json, "safetensors header:"),
        (
            "range",
            wp.clone(),
            out_of_range,
            "safetensors: embeddings out of range",
        ),
        (
            "noemb",
            wp.clone(),
            safetensors(&[("other", "F32", vec![2, 2], f32s(&[0.0; 4]))]),
            "safetensors: no embeddings tensor",
        ),
        (
            "1d",
            wp.clone(),
            safetensors(&[("embeddings", "F32", vec![4], f32s(&[0.0; 4]))]),
            "embeddings must be 2-D",
        ),
        (
            "dtype",
            wp.clone(),
            safetensors(&[("embeddings", "U8", vec![2, 2], vec![0; 4])]),
            "unsupported tensor dtype U8",
        ),
        (
            "mapdtype",
            wp.clone(),
            safetensors(&[
                ("embeddings", "F32", vec![2, 2], f32s(&[0.0; 4])),
                ("mapping", "F32", vec![2], f32s(&[0.0; 2])),
            ]),
            "unsupported mapping dtype F32",
        ),
        (
            "rows",
            wordpiece(&["a", "b", "c"], true),
            ok_st.clone(),
            "2 rows for 3 tokens and no mapping",
        ),
    ];
    for (name, tok, st, want) in cases {
        let dir = t.join(name);
        write_model(&dir, &tok, &st);
        let e = convert_dir(&dir, &dir)
            .err()
            .unwrap_or_else(|| panic!("{name} converted"));
        assert!(e.to_string().contains(want), "{name}: {e}");
        assert!(!dir.join(MODEL_FILE).exists(), "{name}: nothing written");
        assert!(
            dir.join("model.safetensors").exists(),
            "{name}: originals kept"
        );
    }
    // A tokenizer.json that is not JSON.
    let dir = t.join("notjson");
    write_model(&dir, &wp, &ok_st);
    fs::write(dir.join("tokenizer.json"), "{").unwrap();
    let e = open(dir.to_str().unwrap(), false).err().unwrap();
    assert!(e.0.starts_with("tokenizer.json: "), "{e}");
    // A folder with nothing in it is an I/O error.
    let e = convert_dir(&t.join("missing"), &t.join("missing"))
        .err()
        .unwrap();
    assert!(!e.to_string().is_empty());
}

#[test]
fn load_refuses_missing_foreign_and_truncated_files() {
    let t = Tmp::new("load");
    let e = Model::load(&t.join("none")).err().unwrap();
    assert!(e.to_string().contains(MODEL_FILE), "{e}");
    fs::create_dir_all(t.join("foreign")).unwrap();
    fs::write(t.join("foreign").join(MODEL_FILE), [0u8; 64]).unwrap();
    let e = Model::load(&t.join("foreign")).err().unwrap();
    assert!(e.to_string().ends_with("not a Ktesio Build model"), "{e}");
    let dir = t.join("cut");
    tiny(&dir);
    convert_dir(&dir, &dir).unwrap();
    let f = dir.join(MODEL_FILE);
    let bytes = fs::read(&f).unwrap();
    fs::write(&f, &bytes[..bytes.len() - 10]).unwrap();
    let e = Model::load(&dir).err().unwrap();
    assert!(e.to_string().ends_with("truncated"), "{e}");
}

#[test]
fn open_never_fetches_a_local_path() {
    let t = Tmp::new("local");
    let abs = t.join("nothing-here");
    let e = open(abs.to_str().unwrap(), true).err().unwrap();
    assert!(e.to_string().starts_with("model "), "{e}");
    assert!(e.to_string().contains("not found at"), "{e}");
    assert!(!abs.exists(), "nothing was created");
    let e = open("./ktesio-no-such-model", true).err().unwrap();
    assert!(
        e.to_string()
            .contains("not found at ./ktesio-no-such-model"),
        "{e}"
    );
    assert_eq!(
        model_dir("./ktesio-no-such-model"),
        Some(PathBuf::from("./ktesio-no-such-model"))
    );
}

#[test]
fn a_bad_model_name_is_refused_before_any_fetch() {
    let t = Tmp::new("name");
    for name in ["has space", "org/../../etc", "semi;colon", "q?x"] {
        let dir = t.join("dest");
        let e = fetch(name, &dir).err().unwrap();
        assert_eq!(e.to_string(), format!("bad model name {name:?}"));
        assert!(!dir.exists(), "{name}: no folder made");
    }
}

#[test]
fn identifiers_split_into_words() {
    assert_eq!(
        split_ident("parseHTTPConfig_file"),
        "parse HTTP Config file"
    );
    assert_eq!(split_ident("kb-fast"), "kb fast");
    assert_eq!(split_ident("v2Beta"), "v2 Beta");
    assert_eq!(split_ident("ABC"), "ABC");
    assert_eq!(split_ident(""), "");
}

/// Run one test of this binary again in a child with only `envs` set, and
/// check it reached its end (a filter that matched nothing would also exit 0).
fn in_child(test: &str, envs: &[(&str, &str)]) {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("KTESIO_EMBED_CHILD", "1");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let o = cmd.output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        o.status.success() && out.contains("child done"),
        "{test} {envs:?}:\n{out}\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// No temp download (`<file>.part.<pid>`) is left in `dir`.
fn no_parts(dir: &Path) -> bool {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().contains(".part"))
}

fn is_child() -> bool {
    std::env::var_os("KTESIO_EMBED_CHILD").is_some()
}

#[test]
fn models_dir_follows_ktesio_home_then_xdg_then_home() {
    if is_child() {
        let want = std::env::var("WANT").unwrap();
        if want.is_empty() {
            assert_eq!(models_dir(), None);
            let e = open("org/name", false).err().unwrap();
            assert_eq!(e.to_string(), "no cache folder (HOME unset)");
        } else {
            assert_eq!(models_dir(), Some(PathBuf::from(&want)));
            assert_eq!(
                model_dir("org/name"),
                Some(PathBuf::from(&want).join("org--name"))
            );
        }
        println!("child done");
        return;
    }
    let cache = if cfg!(target_os = "macos") {
        "Library/Caches/ktesio/models"
    } else {
        ".cache/ktesio/models"
    };
    let home = format!("/h/{cache}");
    let me = "models_dir_follows_ktesio_home_then_xdg_then_home";
    in_child(
        me,
        &[
            ("KTESIO_HOME", "/kh"),
            ("XDG_CACHE_HOME", "/xdg"),
            ("HOME", "/h"),
            ("WANT", "/kh/models"),
        ],
    );
    in_child(
        me,
        &[
            ("KTESIO_HOME", ""),
            ("XDG_CACHE_HOME", "/xdg"),
            ("HOME", "/h"),
            ("WANT", "/xdg/ktesio/models"),
        ],
    );
    in_child(
        me,
        &[("XDG_CACHE_HOME", ""), ("HOME", "/h"), ("WANT", &home)],
    );
    in_child(me, &[("LOCALAPPDATA", "/h"), ("WANT", &home)]);
    in_child(me, &[("WANT", "")]);
}

#[test]
fn fetch_downloads_from_the_endpoint_and_converts() {
    if is_child() {
        let root = PathBuf::from(std::env::var("ROOT").unwrap());
        let m = open("org/tiny", true).unwrap();
        assert_eq!(m.dim(), 8);
        assert_eq!(m.tokens("parse config"), vec![2, 3]);
        // A repo the endpoint does not have: curl fails and leaves nothing.
        let dir = root.join("home/models/org--gone");
        let e = fetch("org/gone", &dir).err().unwrap();
        assert!(e.0.starts_with("fetch file://"), "{e}");
        assert!(e.0.contains("org/gone/resolve/main/config.json"), "{e}");
        assert!(no_parts(&dir));
        assert!(!dir.join(MODEL_FILE).exists());
        // Without permission to fetch, a missing hub model is only reported.
        let e = open("org/other", false).err().unwrap();
        assert!(e.0.contains("not found at"), "{e}");
        println!("child done");
        return;
    }
    let t = Tmp::new("fetch");
    tiny(&t.join("hub/org/tiny/resolve/main"));
    // int-gr9eha#ac6: a temp file a killed fetch left is removed by the next.
    let left = t.join("home/models/org--tiny/model.safetensors.part.1");
    fs::create_dir_all(left.parent().unwrap()).unwrap();
    fs::write(&left, b"half a download").unwrap();
    let root = t.0.to_str().unwrap().to_string();
    let home = format!("{root}/home");
    let endpoint = format!("file://{root}/hub");
    let path = std::env::var("PATH").unwrap_or_default();
    in_child(
        "fetch_downloads_from_the_endpoint_and_converts",
        &[
            ("ROOT", &root),
            ("KTESIO_HOME", &home),
            ("KTESIO_HF_ENDPOINT", &endpoint),
            ("PATH", &path),
        ],
    );
    let dir = t.join("home/models/org--tiny");
    assert!(dir.join(MODEL_FILE).is_file());
    assert!(!dir.join("model.safetensors").exists(), "originals removed");
    assert!(no_parts(&dir), "temp files removed");
}

/// int-gr9eha#ac6: two processes that fetch the same model at once, through
/// a slow mirror, both end with a loading model, and the folder survives
/// with no temp files left.
#[cfg(unix)]
#[test]
fn two_processes_fetching_one_model_both_load_it() {
    if is_child() {
        let m = open("org/tiny", true).unwrap();
        assert_eq!(m.tokens("parse config"), vec![2, 3]);
        println!("child done");
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let t = Tmp::new("race");
    tiny(&t.join("hub/org/tiny/resolve/main"));
    let root = t.0.to_str().unwrap().to_string();
    let path = std::env::var("PATH").unwrap_or_default();
    // A slow mirror: the real curl, then a pause before the file is used, so
    // the two fetches overlap.
    let bin = t.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = format!("#!/bin/sh\nPATH='{path}' curl \"$@\" || exit $?\n/bin/sleep 0.3\n");
    fs::write(bin.join("curl"), script).unwrap();
    fs::set_permissions(bin.join("curl"), fs::Permissions::from_mode(0o755)).unwrap();
    let test = "two_processes_fetching_one_model_both_load_it";
    let kids: Vec<_> = (0..2)
        .map(|_| {
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture", "--test-threads=1"])
                .env_clear()
                .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
                .env("KTESIO_EMBED_CHILD", "1")
                .env("KTESIO_HOME", format!("{root}/home"))
                .env("KTESIO_HF_ENDPOINT", format!("file://{root}/hub"))
                .env("PATH", &bin)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for k in kids {
        let o = k.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(
            o.status.success() && out.contains("child done"),
            "{out}\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    let dir = t.join("home/models/org--tiny");
    assert!(Model::load(&dir).is_ok(), "the folder survives");
    let left: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, [MODEL_FILE], "no downloads or temp files left");
}
