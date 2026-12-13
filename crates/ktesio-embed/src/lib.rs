//! Local embeddings without a runtime: static token embeddings in the
//! model2vec format, mean-pooled and normalized. Encoding a sentence is a
//! tokenizer pass plus a few hundred vector adds, so it costs microseconds
//! and needs no ONNX runtime, no tokenizer crate and no async stack.
//!
//! A model2vec model (safetensors + tokenizer.json) is converted once into a
//! compact `model.kte` file: vocabulary, per-row scales and i8 rows, about a
//! quarter of the original size. Loading memory-maps it.
//!
//! Vectors handed to the store are quantized too ([`Vector`]): one f32 scale
//! plus `dim` i8 values, compared with an integer dot product.

mod convert;
mod tokenize;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub use convert::{Fetch, MAX_FILE_BYTES, MAX_TOKENIZER_BYTES, convert_dir, fetch};

/// The default model: small, English, 256 dimensions (~8 MB on disk once converted).
pub const DEFAULT_MODEL: &str = "minishlab/potion-base-8M";
pub const MODEL_FILE: &str = "model.kte";
const MAGIC: &[u8; 4] = b"KTE1";

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// How words are split into vocabulary pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// BERT WordPiece: continuation pieces start with `##`.
    WordPiece = 0,
    /// SentencePiece unigram: word-initial pieces start with `▁`.
    Unigram = 1,
}

pub struct Model {
    map: memmap2::Mmap,
    dim: usize,
    vocab: HashMap<Box<str>, u32>,
    unk: Option<u32>,
    lowercase: bool,
    scheme: Scheme,
    /// Offsets into `map`.
    weights_at: Option<usize>,
    mapping_at: Option<usize>,
    scales_at: usize,
    rows_at: usize,
    /// Content hash of the model file, so cached vectors know their model.
    pub id: String,
    /// The identity of the file this model was read from ([`file_id`]), so
    /// a sync can tell the model is unchanged without loading it.
    pub file: String,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}
fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

impl Model {
    /// Load `<dir>/model.kte`.
    pub fn load(dir: &Path) -> Result<Model> {
        let path = dir.join(MODEL_FILE);
        convert::regular(&path)?;
        let f = fs::File::open(&path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
        // SAFETY: the file is only read; Ktesio Build replaces it by rename, never in place.
        let map = unsafe { memmap2::Mmap::map(&f)? };
        let file = ident(&f.metadata()?);
        let b = &map[..];
        if b.len() < 24 || &b[..4] != MAGIC {
            return Err(Error(format!(
                "{}: not a Ktesio Build model",
                path.display()
            )));
        }
        let dim = u32_at(b, 4) as usize;
        let n = u32_at(b, 8) as usize;
        let rows = u32_at(b, 12) as usize;
        let unk = u32_at(b, 16);
        let flags = b[20];
        let scheme = if b[21] == 1 {
            Scheme::Unigram
        } else {
            Scheme::WordPiece
        };
        // Every count and offset comes from the file, so each is checked
        // against its length: a bad file is an error, never a panic.
        let truncated = || Error(format!("{}: truncated", path.display()));
        // A vocabulary entry takes at least its two length bytes.
        if n > (b.len() - 24) / 2 {
            return Err(truncated());
        }
        let mut at = 24;
        let mut vocab = HashMap::with_capacity(n);
        for i in 0..n {
            let len = b.get(at..at + 2).ok_or_else(truncated)?;
            let len = u16::from_le_bytes([len[0], len[1]]) as usize;
            at += 2;
            let s = b.get(at..at + len).ok_or_else(truncated)?;
            let s = std::str::from_utf8(s).map_err(|e| Error(e.to_string()))?;
            vocab.insert(s.into(), i as u32);
            at += len;
        }
        let at = at.div_ceil(4) * 4;
        let table = 4 * n;
        let weights_at = (flags & 2 != 0).then_some(at);
        let mapping_at =
            (flags & 4 != 0).then(|| at + if weights_at.is_some() { table } else { 0 });
        let scales_at = mapping_at.or(weights_at).map_or(at, |t| t + table);
        let rows_at = rows
            .checked_mul(4)
            .and_then(|s| scales_at.checked_add(s))
            .filter(|&r| r <= b.len())
            .ok_or_else(truncated)?;
        rows.checked_mul(dim)
            .and_then(|s| rows_at.checked_add(s))
            .filter(|&end| end <= b.len())
            .ok_or_else(truncated)?;
        // Every token must point at a row, as `row` reads it unchecked.
        let corrupt = |why: &str| Error(format!("{}: {why}", path.display()));
        match mapping_at {
            Some(m) => {
                if (0..n).any(|i| u32_at(b, m + 4 * i) as usize >= rows) {
                    return Err(corrupt("a token maps past the last row"));
                }
            }
            None if n > rows => return Err(corrupt("fewer rows than tokens")),
            None => {}
        }
        let id = format!("{:016x}", fnv(&b[..b.len().min(1 << 20)]) ^ b.len() as u64);
        Ok(Model {
            map,
            dim,
            vocab,
            unk: (unk != 0).then(|| unk - 1),
            lowercase: flags & 1 != 0,
            scheme,
            weights_at,
            mapping_at,
            scales_at,
            rows_at,
            id,
            file,
        })
    }

    pub fn dim(&self) -> usize {
        self.dim
    }

    /// The whole model file. [`Model::id`] hashes only its first MiB, so
    /// two models with one large vocabulary can share it; hashing this
    /// tells them apart.
    pub fn bytes(&self) -> &[u8] {
        &self.map
    }

    fn row(&self, tok: u32) -> (f32, &[u8]) {
        let b = &self.map[..];
        let r = match self.mapping_at {
            Some(m) => u32_at(b, m + 4 * tok as usize) as usize,
            None => tok as usize,
        };
        let scale = f32_at(b, self.scales_at + 4 * r);
        let at = self.rows_at + r * self.dim;
        (scale, &b[at..at + self.dim])
    }

    /// Token ids for `text`, unknown pieces dropped (as model2vec does).
    pub fn tokens(&self, text: &str) -> Vec<u32> {
        let mut out = Vec::new();
        tokenize::encode(text, self, &mut out);
        out
    }

    /// Mean-pooled, L2-normalized embedding. `None` if no token is known.
    pub fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let toks = self.tokens(text);
        if toks.is_empty() {
            return None;
        }
        let mut acc = vec![0f32; self.dim];
        let b = &self.map[..];
        for &t in &toks {
            let w = self
                .weights_at
                .map(|at| f32_at(b, at + 4 * t as usize))
                .unwrap_or(1.0);
            let (s, row) = self.row(t);
            let k = s * w;
            for (a, &x) in acc.iter_mut().zip(row) {
                *a += k * (x as i8) as f32;
            }
        }
        let norm = acc.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm == 0.0 || !norm.is_finite() {
            return None;
        }
        acc.iter_mut().for_each(|x| *x /= norm);
        Some(acc)
    }
}

/// A quantized, normalized vector: 4-byte f32 scale then `dim` i8 values.
pub struct Vector;

impl Vector {
    pub fn quantize(v: &[f32]) -> Vec<u8> {
        let max = v.iter().fold(0f32, |m, x| m.max(x.abs()));
        let scale = if max > 0.0 { max / 127.0 } else { 1.0 };
        let mut out = Vec::with_capacity(4 + v.len());
        out.extend_from_slice(&scale.to_le_bytes());
        out.extend(
            v.iter()
                .map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8 as u8),
        );
        out
    }

    /// Cosine similarity of two quantized normalized vectors.
    pub fn dot(a: &[u8], b: &[u8]) -> f32 {
        if a.len() != b.len() || a.len() < 5 {
            return 0.0;
        }
        let sa = f32_at(a, 0);
        let sb = f32_at(b, 0);
        let mut acc: i32 = 0;
        for (x, y) in a[4..].iter().zip(&b[4..]) {
            acc += (*x as i8 as i32) * (*y as i8 as i32);
        }
        acc as f32 * sa * sb
    }
}

/// The identity of the model file `spec` names, from one `stat`: device,
/// inode, mtime and length on unix, mtime and length elsewhere. The file is
/// replaced by rename, never in place, so the same identity means the same
/// model. `None` when there is no such file.
pub fn file_id(spec: &str) -> Option<String> {
    let path = model_dir(spec)?.join(MODEL_FILE);
    fs::metadata(path).ok().map(|m| ident(&m))
}

fn ident(m: &fs::Metadata) -> String {
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        format!("{}:{}:{mtime}:{}", m.dev(), m.ino(), m.len())
    }
    #[cfg(not(unix))]
    {
        format!("{mtime}:{}", m.len())
    }
}

pub(crate) fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Where models are kept: `$KTESIO_HOME/models` or the user cache folder,
/// shared by every repo on the machine so a model is fetched once.
pub fn models_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("KTESIO_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(h).join("models"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x).join("ktesio/models"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    let home = PathBuf::from(home);
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Caches/ktesio/models")
    } else {
        home.join(".cache/ktesio/models")
    })
}

/// Folder for a model given as a hub name (`org/name`) or a local path.
pub fn model_dir(spec: &str) -> Option<PathBuf> {
    let p = Path::new(spec);
    if p.is_absolute() || spec.starts_with('.') {
        return Some(p.to_path_buf());
    }
    Some(models_dir()?.join(spec.replace('/', "--")))
}

/// Load the model named by `spec`, fetching and converting it on first use
/// when `fetch_ok`. Never fetches a local path, and never deletes a file in
/// one: only a hub model's downloads in the cache are removed once converted.
/// A hub model that fails to convert or load is removed from the cache, so
/// the next fetch starts over instead of failing on the same files forever.
/// A hub model's folder is written and removed only under its fetch lock,
/// and never removed while its `model.kte` loads. A fetch uses the full
/// limits ([`Fetch::Full`]).
pub fn open(spec: &str, fetch_ok: bool) -> Result<Model> {
    open_with(spec, if fetch_ok { Fetch::Full } else { Fetch::No })
}

/// [`open`], fetching a missing hub model as `how` allows.
pub fn open_with(spec: &str, how: Fetch) -> Result<Model> {
    let fetch_ok = how != Fetch::No;
    let local = Path::new(spec).is_absolute() || spec.starts_with('.');
    if !local {
        convert::check_name(spec)?;
    }
    let dir = model_dir(spec).ok_or_else(|| Error("no cache folder (HOME unset)".into()))?;
    let has = |f: &str| dir.join(f).is_file();
    let not_found = || Error(format!("model {spec} not found at {}", dir.display()));
    if local {
        if has(MODEL_FILE) {
            return Model::load(&dir);
        }
        if has("model.safetensors") {
            convert_dir(&dir, &dir)?;
            return Model::load(&dir);
        }
        return Err(not_found());
    }
    // A hub model: `dir` is one checked folder inside ktb's cache. A model
    // that loads needs no lock: `model.kte` is only ever replaced by rename.
    if has(MODEL_FILE) {
        if let Ok(m) = Model::load(&dir) {
            return Ok(m);
        }
    } else if !has("model.safetensors") && !fetch_ok {
        return Err(not_found());
    }
    let _lock = convert::FetchLock::take(&dir, how.wait())?;
    // Look again: another ktb may have finished the model while this one waited.
    let got = if has(MODEL_FILE) {
        Model::load(&dir)
    } else if has("model.safetensors") {
        convert_dir(&dir, &dir).and_then(|()| {
            convert::remove_originals(&dir);
            Model::load(&dir)
        })
    } else if fetch_ok {
        convert::download(spec, &dir, how).and_then(|()| Model::load(&dir))
    } else {
        return Err(not_found());
    };
    // A ktb that takes no lock (an older build) may have finished it meanwhile.
    let got = got.or_else(|e| Model::load(&dir).map_err(|_| e));
    if got.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    got
}

/// Split code identifiers into words: `parseHTTPConfig_file` → `parse HTTP Config file`.
pub fn split_ident(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let cs: Vec<char> = s.chars().collect();
    for (i, &c) in cs.iter().enumerate() {
        if c == '_' || c == '-' {
            out.push(' ');
            continue;
        }
        if i > 0 && c.is_uppercase() {
            let p = cs[i - 1];
            let next_lower = cs.get(i + 1).is_some_and(|n| n.is_lowercase());
            if p.is_lowercase() || p.is_ascii_digit() || (p.is_uppercase() && next_lower) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Write a tiny WordPiece model2vec-style folder and convert it.
    pub fn tiny_model(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        let words = [
            "[PAD]", "[UNK]", "parse", "config", "file", "##s", "export", "csv", "money", "pay",
            "##ment", "user", "login",
        ];
        let dim = 8;
        let mut data = Vec::new();
        for (i, _) in words.iter().enumerate() {
            for d in 0..dim {
                let v: f32 = if d == i % dim { 1.0 } else { 0.05 * d as f32 };
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        let header = serde_json::json!({
            "embeddings": {"dtype": "F32", "shape": [words.len(), dim], "data_offsets": [0, data.len()]}
        })
        .to_string();
        let mut st = Vec::new();
        st.extend_from_slice(&(header.len() as u64).to_le_bytes());
        st.extend_from_slice(header.as_bytes());
        st.extend_from_slice(&data);
        fs::write(dir.join("model.safetensors"), st).unwrap();
        let vocab: serde_json::Map<String, serde_json::Value> = words
            .iter()
            .enumerate()
            .map(|(i, w)| (w.to_string(), serde_json::json!(i)))
            .collect();
        let tok = serde_json::json!({
            "normalizer": {"type": "BertNormalizer", "lowercase": true},
            "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##", "vocab": vocab}
        });
        fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
        fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
        convert_dir(dir, dir).unwrap();
    }

    #[test]
    fn embeds_and_ranks() {
        let d = std::env::temp_dir().join(format!("ktesio-embed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        tiny_model(&d);
        assert!(d.join("model.safetensors").exists(), "originals kept");
        let m = Model::load(&d).unwrap();
        assert_eq!(m.dim(), 8);
        assert_eq!(m.tokens("Payments"), vec![9, 10, 5]);
        assert_eq!(m.tokens("zzz parse"), vec![2], "unknown dropped");
        let a = Vector::quantize(&m.embed("parse config files").unwrap());
        let b = Vector::quantize(&m.embed(&split_ident("parseConfig")).unwrap());
        let c = Vector::quantize(&m.embed("money payment").unwrap());
        assert!(Vector::dot(&a, &b) > Vector::dot(&a, &c));
        assert!((Vector::dot(&a, &a) - 1.0).abs() < 0.02);
        assert!(m.embed("qqq").is_none());
    }

    #[test]
    fn splits_identifiers() {
        assert_eq!(
            split_ident("parseHTTPConfig_file"),
            "parse HTTP Config file"
        );
        assert_eq!(split_ident("kb-fast"), "kb fast");
    }
}
