//! A model is read from the network or from a folder the repo names, so a
//! broken or hostile one must be an error, never a panic (the release build
//! aborts on one, taking the MCP server with it), an unbounded download or a
//! deleted file. The fetch checks run in a child process so their
//! environment never leaks into the other tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ktesio_embed::{
    MAX_FILE_BYTES, MAX_TOKENIZER_BYTES, MODEL_FILE, Model, convert_dir, fetch, open,
};
use serde_json::{Value, json};

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("ktesio-badmodel-{name}-{}", std::process::id()));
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

/// A safetensors file from `(name, dtype, shape, bytes)`; the header length
/// is `len` when given, else the real one.
fn safetensors_with(ts: &[(&str, &str, Vec<u64>, Vec<u8>)], len: Option<u64>) -> Vec<u8> {
    let mut header = serde_json::Map::new();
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
    let mut out = len.unwrap_or(h.len() as u64).to_le_bytes().to_vec();
    out.extend_from_slice(h.as_bytes());
    out.extend_from_slice(&data);
    out
}

fn safetensors(ts: &[(&str, &str, Vec<u64>, Vec<u8>)]) -> Vec<u8> {
    safetensors_with(ts, None)
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn i32s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn wordpiece(words: &[&str]) -> Value {
    let vocab: serde_json::Map<String, Value> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.to_string(), json!(i)))
        .collect();
    json!({
        "normalizer": {"type": "BertNormalizer", "lowercase": true},
        "model": {"type": "WordPiece", "unk_token": "[UNK]", "vocab": vocab}
    })
}

fn write_model(dir: &Path, tok: &Value, st: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
    fs::write(dir.join("model.safetensors"), st).unwrap();
    fs::write(dir.join("config.json"), "{}").unwrap();
}

const WORDS: &[&str] = &["[UNK]", "parse", "config", "file", "##s", "pay", "##ment"];
const DIM: usize = 4;

/// A valid WordPiece model folder, its rows given by a ramp, with a weight
/// per token and a row mapping when `mapped` (token i uses row i / 2).
fn good(dir: &Path, mapped: bool) {
    let rows = if mapped {
        WORDS.len().div_ceil(2)
    } else {
        WORDS.len()
    };
    let v: Vec<f32> = (0..rows * DIM).map(|i| (i % 7) as f32 - 3.0).collect();
    let mut ts = vec![("embeddings", "F32", vec![rows as u64, DIM as u64], f32s(&v))];
    if mapped {
        let w: Vec<f32> = (0..WORDS.len()).map(|i| 1.0 + i as f32).collect();
        let m: Vec<i32> = (0..WORDS.len() as i32).map(|i| i / 2).collect();
        ts.push(("weights", "F32", vec![WORDS.len() as u64], f32s(&w)));
        ts.push(("mapping", "I32", vec![WORDS.len() as u64], i32s(&m)));
    }
    write_model(dir, &wordpiece(WORDS), &safetensors(&ts));
}

/// The bytes of a converted `model.kte`.
fn kte(t: &Tmp, name: &str, mapped: bool) -> Vec<u8> {
    let dir = t.join(name);
    good(&dir, mapped);
    convert_dir(&dir, &dir).unwrap();
    fs::read(dir.join(MODEL_FILE)).unwrap()
}

/// Load `bytes` as a model; when it loads, embed text through every token.
fn try_load(dir: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(MODEL_FILE), bytes).unwrap();
    let m = Model::load(dir).map_err(|e| e.0)?;
    for text in [
        "parse configs",
        "payment file",
        "zzz",
        "Parse, config: files!",
    ] {
        let _ = m.embed(text);
    }
    Ok(())
}

/// A small deterministic generator, so a failure reproduces.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn shapes_that_do_not_fit_their_data_are_errors() {
    // int-p3rsze#ac2
    let t = Tmp::new("shapes");
    let wp = wordpiece(&["alpha", "beta"]);
    let four = f32s(&[1.0, 0.0, 0.0, 1.0]);
    let cases: Vec<(&str, Value, Vec<u8>, &str)> = vec![
        (
            "more-rows-than-data",
            wp.clone(),
            safetensors(&[("embeddings", "F32", vec![1000, 2], four.clone())]),
            "shape [1000, 2] does not fit its 4 values",
        ),
        (
            "no-rows",
            wp.clone(),
            safetensors(&[
                ("embeddings", "F32", vec![0, 2], vec![]),
                ("mapping", "I32", vec![2], i32s(&[0, 0])),
            ]),
            "shape [0, 2]",
        ),
        (
            "no-dims",
            wp.clone(),
            safetensors(&[("embeddings", "F32", vec![2, 0], vec![])]),
            "shape [2, 0]",
        ),
        (
            "huge-shape",
            wp.clone(),
            safetensors(&[("embeddings", "F32", vec![u64::MAX / 2, 4], four.clone())]),
            "does not fit its 4 values",
        ),
        (
            "header-length-overflows",
            wp.clone(),
            safetensors_with(
                &[("embeddings", "F32", vec![2, 2], four.clone())],
                Some(u64::MAX - 3),
            ),
            "safetensors: bad header",
        ),
    ];
    for (name, tok, st, want) in cases {
        let dir = t.join(name);
        write_model(&dir, &tok, &st);
        let e = convert_dir(&dir, &dir)
            .err()
            .unwrap_or_else(|| panic!("{name} converted"));
        assert!(e.0.contains(want), "{name}: {e}");
        assert!(!dir.join(MODEL_FILE).exists(), "{name}: nothing written");
    }

    // An unknown-token id past the vocabulary is dropped, not overflowed.
    let dir = t.join("unk");
    let tok = json!({"model": {"type": "Unigram", "unk_id": u32::MAX as u64,
        "vocab": [["▁alpha", -1.0], ["▁beta", -1.0]]}});
    write_model(
        &dir,
        &tok,
        &safetensors(&[("embeddings", "F32", vec![2, 2], four.clone())]),
    );
    convert_dir(&dir, &dir).unwrap();
    let m = Model::load(&dir).unwrap();
    assert_eq!(m.tokens("alpha beta"), vec![0, 1]);

    // A piece longer than the format holds is cut on a char boundary, so the
    // converted model still loads (int-p3rsze#ac3).
    let dir = t.join("long-piece");
    let long = "é".repeat(40_000);
    write_model(
        &dir,
        &wordpiece(&["alpha", long.as_str()]),
        &safetensors(&[("embeddings", "F32", vec![2, 2], four)]),
    );
    convert_dir(&dir, &dir).unwrap();
    let m = Model::load(&dir).unwrap();
    assert_eq!(m.tokens("alpha"), vec![0]);
}

#[test]
fn garbled_model_folders_convert_or_fail_without_a_panic() {
    // int-p3rsze#ac2, int-p3rsze#ac3
    let t = Tmp::new("garble");
    let src = t.join("src");
    good(&src, true);
    let st = fs::read(src.join("model.safetensors")).unwrap();
    let tok = fs::read(src.join("tokenizer.json")).unwrap();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let dir = t.join("m");
    for round in 0..400 {
        let (mut st, mut tok) = (st.clone(), tok.clone());
        // Digits in the JSON move shapes, offsets and ids; other bytes break it.
        let (target, digits_only) = match round % 3 {
            0 => (&mut st, true),
            1 => (&mut tok, true),
            _ => (&mut st, false),
        };
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(target.len());
            if digits_only && target[i].is_ascii_digit() {
                target[i] = b'0' + rng.below(10) as u8;
            } else if !digits_only {
                target[i] = rng.next() as u8;
            }
        }
        if round % 5 == 0 {
            let cut = rng.below(st.len());
            st.truncate(cut);
        }
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("model.safetensors"), &st).unwrap();
        fs::write(dir.join("tokenizer.json"), &tok).unwrap();
        if convert_dir(&dir, &dir).is_ok() {
            let bytes = fs::read(dir.join(MODEL_FILE)).unwrap();
            try_load(&dir, &bytes).unwrap_or_else(|e| panic!("round {round}: {e}"));
        }
    }
}

#[test]
fn truncated_and_corrupted_model_files_are_errors() {
    // int-p3rsze#ac3
    let t = Tmp::new("kte");
    for mapped in [false, true] {
        let good = kte(&t, &format!("good-{mapped}"), mapped);
        let dir = t.join("cut");
        try_load(&dir, &good).unwrap();
        for len in 0..good.len() {
            let e = try_load(&dir, &good[..len]).err();
            assert!(e.is_some(), "mapped {mapped}: cut to {len} bytes loaded");
        }

        // Counts the file cannot hold.
        for (at, name) in [(4, "dims"), (8, "tokens"), (12, "rows")] {
            let mut b = good.clone();
            b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let e = try_load(&dir, &b).err();
            assert!(e.is_some(), "mapped {mapped}: {name} = u32::MAX loaded");
        }
    }

    // Fewer rows than tokens, with no mapping: token 6 would read past them.
    let mut b = kte(&t, "rows", false);
    b[12..16].copy_from_slice(&2u32.to_le_bytes());
    let e = try_load(&t.join("rows-out"), &b).unwrap_err();
    assert!(e.ends_with("fewer rows than tokens"), "{e}");

    // A mapping entry past the last row.
    let mut b = kte(&t, "map", true);
    let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let mut at = 24;
    for _ in 0..n {
        at += 2 + u16::from_le_bytes([b[at], b[at + 1]]) as usize;
    }
    let mapping_at = at.div_ceil(4) * 4 + 4 * n; // after the weights
    b[mapping_at + 4..mapping_at + 8].copy_from_slice(&1_000_000u32.to_le_bytes());
    let e = try_load(&t.join("map-out"), &b).unwrap_err();
    assert!(e.ends_with("a token maps past the last row"), "{e}");

    // Random bytes over a good file: an error or a model that embeds.
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let dir = t.join("flip");
    for mapped in [false, true] {
        let good = kte(&t, &format!("seed-{mapped}"), mapped);
        for _ in 0..1500 {
            let mut b = good.clone();
            for _ in 0..1 + rng.below(3) {
                // Mostly the header and vocabulary, where the counts live.
                let i = if rng.below(2) == 0 {
                    4 + rng.below(20)
                } else {
                    rng.below(b.len())
                };
                b[i] = rng.next() as u8;
            }
            let _ = try_load(&dir, &b);
        }
    }
}

#[test]
fn a_model_file_over_the_cap_is_not_read() {
    // int-p3rsze#ac1
    let t = Tmp::new("cap");
    for (big, cap) in [
        ("model.safetensors", MAX_FILE_BYTES),
        ("tokenizer.json", MAX_TOKENIZER_BYTES),
    ] {
        let dir = t.join(big);
        good(&dir, false);
        // Sparse: no disk is written for the hole.
        let f = fs::File::create(dir.join(big)).unwrap();
        f.set_len(cap + 1).unwrap();
        drop(f);
        let e = convert_dir(&dir, &dir).unwrap_err();
        assert!(
            e.0.contains(&format!("over the {cap}-byte limit")),
            "{big}: {e}"
        );
    }
    assert_eq!(MAX_TOKENIZER_BYTES, 64 << 20);

    // An i8 tensor under the file cap whose values would take four times
    // its size as f32s is refused before it is widened.
    let dir = t.join("widen");
    good(&dir, false);
    let values = (1u64 << 28) + 4;
    let header = format!(
        r#"{{"embeddings":{{"dtype":"I8","shape":[{},4],"data_offsets":[0,{values}]}}}}"#,
        values / 4
    );
    let mut st = (header.len() as u64).to_le_bytes().to_vec();
    st.extend_from_slice(header.as_bytes());
    let f = fs::File::create(dir.join("model.safetensors")).unwrap();
    use std::io::Write;
    (&f).write_all(&st).unwrap();
    f.set_len(st.len() as u64 + values).unwrap();
    drop(f);
    let e = convert_dir(&dir, &dir).unwrap_err();
    assert!(
        e.0.contains("a I8 tensor of 268435460 values, over the limit"),
        "{e}"
    );
}

#[test]
fn a_local_folder_keeps_its_files() {
    // int-p3rsze#ac4
    let t = Tmp::new("local");
    let dir = t.join("mine");
    good(&dir, false);
    let before: Vec<Vec<u8>> = ["config.json", "tokenizer.json", "model.safetensors"]
        .iter()
        .map(|f| fs::read(dir.join(f)).unwrap())
        .collect();
    convert_dir(&dir, &dir).unwrap();
    let m = open(dir.to_str().unwrap(), false).unwrap();
    assert_eq!(m.tokens("parse"), vec![1]);
    for (f, want) in ["config.json", "tokenizer.json", "model.safetensors"]
        .iter()
        .zip(before)
    {
        assert_eq!(fs::read(dir.join(f)).unwrap(), want, "{f} kept unchanged");
    }
    // A hub name that could leave the cache folder is refused before it is
    // used as a path (a backslash is a separator on Windows).
    for name in [r"org\..\..\Users\me\model", "org/..", "a b/c"] {
        let e = open(name, false).err().unwrap();
        assert_eq!(e.0, format!("bad model name {name:?}"));
    }
}

/// Run one test of this binary again in a child with only `envs` set, and
/// check it reached its end.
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

#[test]
fn fetch_is_https_only_bounded_and_cleans_only_the_cache() {
    if std::env::var_os("KTESIO_EMBED_CHILD").is_some() {
        let root = PathBuf::from(std::env::var("ROOT").unwrap());
        let cache = root.join("home/models");
        let dir = cache.join("org--tiny");
        match std::env::var("MODE").unwrap().as_str() {
            "http" => {
                // Plain http is refused before any connection.
                let e = fetch("org/tiny", &dir).unwrap_err();
                assert!(e.0.contains("rotocol"), "{e}");
                assert!(!dir.join("config.json").exists());
            }
            "args" => {
                // The stand-in curl fails; nothing is left behind.
                let e = fetch("org/tiny", &dir).unwrap_err();
                assert!(e.0.starts_with("fetch https://hub.invalid/"), "{e}");
                assert!(no_parts(&dir));
            }
            "big" => {
                // The stand-in curl "succeeds" with a file over the cap, as
                // a server that announces no size can make it.
                let e = fetch("org/tiny", &dir).unwrap_err();
                assert!(e.0.contains("over the 1073741824-byte limit"), "{e}");
                assert!(no_parts(&dir));
                assert!(!dir.join("config.json").exists());
            }
            _ => {
                // int-p3rsze#ac4: downloads left in the cache by an earlier
                // run are converted and removed, as a fresh fetch removes them.
                let left = cache.join("org--left");
                good(&left, false);
                let m = open("org/left", false).unwrap();
                assert_eq!(m.tokens("parse"), vec![1]);
                assert!(left.join(MODEL_FILE).is_file());
                for f in ["config.json", "tokenizer.json", "model.safetensors"] {
                    assert!(!left.join(f).exists(), "{f} removed from the cache");
                }
                // A cached hub model that does not load is removed, so the
                // next fetch starts over; so is one that does not convert.
                let broken = cache.join("org--broken");
                fs::create_dir_all(&broken).unwrap();
                fs::write(broken.join(MODEL_FILE), b"KTE1 and then nothing").unwrap();
                assert!(open("org/broken", false).is_err());
                assert!(!broken.exists(), "a broken cached model is removed");
                let bad = cache.join("org--bad");
                write_model(&bad, &wordpiece(WORDS), b"garbage");
                assert!(open("org/bad", false).is_err());
                assert!(!bad.exists(), "an unconvertible download is removed");
                // A missing model is only reported, and the cache is kept.
                assert!(open("org/none", false).is_err());
                assert!(left.join(MODEL_FILE).is_file());
                // An empty name would be the cache folder itself.
                assert_eq!(open("", false).err().unwrap().0, "bad model name \"\"");
                assert!(left.join(MODEL_FILE).is_file());
            }
        }
        println!("child done");
        return;
    }
    // int-p3rsze#ac1
    let t = Tmp::new("fetch");
    let root = t.0.to_str().unwrap().to_string();
    let home = format!("{root}/home");
    let path = std::env::var("PATH").unwrap_or_default();
    let me = "fetch_is_https_only_bounded_and_cleans_only_the_cache";
    let child = |mode: &str, path: &str| {
        let endpoint = if mode == "http" {
            "http://127.0.0.1:9"
        } else {
            "https://hub.invalid"
        };
        in_child(
            me,
            &[
                ("MODE", mode),
                ("ROOT", &root),
                ("KTESIO_HOME", &home),
                ("KTESIO_HF_ENDPOINT", endpoint),
                ("PATH", path),
            ],
        )
    };
    child("left", &path);

    // The checks below run curl, or a shell script standing in for it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        child("http", &path);
        // A stand-in curl on PATH notes the flags it was given; in "big" mode
        // it writes a sparse file one byte over the cap and exits 0.
        let bin = t.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let args = t.join("curl-args");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n\
             while [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\n\
             [ \"$MODE\" = big ] || exit 22\n\
             /bin/dd if=/dev/null of=\"$out\" bs=1 seek={} 2>/dev/null\n",
            args.display(),
            MAX_FILE_BYTES + 1
        );
        fs::write(bin.join("curl"), script).unwrap();
        fs::set_permissions(bin.join("curl"), fs::Permissions::from_mode(0o755)).unwrap();
        child("args", bin.to_str().unwrap());
        let got = fs::read_to_string(&args).unwrap();
        let got: Vec<&str> = got.lines().collect();
        let has = |flag: &str, value: &str| got.windows(2).any(|w| w == [flag, value]);
        assert!(has("--proto", "=https,file"), "{got:?}");
        assert!(has("--proto-redir", "=https"), "{got:?}");
        assert!(
            has("--max-filesize", &MAX_FILE_BYTES.to_string()),
            "{got:?}"
        );
        assert!(has("--max-time", "600"), "{got:?}");
        child("big", bin.to_str().unwrap());
    }
}

#[cfg(unix)]
#[test]
fn devices_fifos_and_symlinks_out_are_handled() {
    // int-p3rsze#ac1
    use std::os::unix::fs::symlink;
    let t = Tmp::new("special");
    // A link to /dev/zero reports no size and never ends; it is refused.
    for f in ["tokenizer.json", "model.safetensors"] {
        let dir = t.join(&format!("zero-{f}"));
        good(&dir, false);
        fs::remove_file(dir.join(f)).unwrap();
        symlink("/dev/zero", dir.join(f)).unwrap();
        let e = convert_dir(&dir, &dir).unwrap_err();
        assert!(e.0.ends_with("not a regular file"), "{f}: {e}");
    }
    // A FIFO would block the open forever; it is refused before.
    let dir = t.join("fifo");
    good(&dir, false);
    fs::remove_file(dir.join("tokenizer.json")).unwrap();
    let st = Command::new("mkfifo")
        .arg(dir.join("tokenizer.json"))
        .status()
        .unwrap();
    assert!(st.success());
    let e = convert_dir(&dir, &dir).unwrap_err();
    assert!(e.0.ends_with("not a regular file"), "{e}");
    let kte = t.join("fifo-kte");
    fs::create_dir_all(&kte).unwrap();
    let st = Command::new("mkfifo")
        .arg(kte.join(MODEL_FILE))
        .status()
        .unwrap();
    assert!(st.success());
    let e = Model::load(&kte).err().unwrap();
    assert!(e.0.ends_with("not a regular file"), "{e}");
    // A link to a regular file elsewhere is fine, as in a Hugging Face
    // snapshot folder whose files link to its blobs.
    let blobs = t.join("blobs");
    good(&blobs, false);
    let snap = t.join("snapshot");
    fs::create_dir_all(&snap).unwrap();
    for f in ["tokenizer.json", "model.safetensors"] {
        symlink(blobs.join(f), snap.join(f)).unwrap();
    }
    let m = open(snap.to_str().unwrap(), false).unwrap();
    assert_eq!(m.tokens("parse"), vec![1]);
    assert!(blobs.join("model.safetensors").is_file(), "blobs kept");
}
