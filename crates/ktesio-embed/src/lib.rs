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
pub const MODEL_FILE: &str = "model.kte2";
/// Legacy `KTE1` filename written by older `ktb` releases, kept separate so
/// old and new `ktb` binaries can share the same user model cache cleanly.
pub const LEGACY_MODEL_FILE: &str = "model.kte";
/// Legacy format (`KTE1`, sequential length-prefixed vocab) and zero-copy
/// format (`KTE2`, mmap'd sorted vocab index + string pool).
const MAGIC_V1: &[u8; 4] = b"KTE1";
pub(crate) const MAGIC_V2: &[u8; 4] = b"KTE2";
const KTE2_ENTRY_BYTES: usize = 12;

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

enum Vocab {
    /// Legacy `KTE1`: heap-allocated map built on load.
    Owned(HashMap<Box<str>, u32>),
    /// Zero-copy `KTE2`: sorted `(offset: u32, len: u16, pad: u16, tok_id: u32)`
    /// table and UTF-8 string pool read directly from `Model::map`.
    Mmap {
        index_at: usize,
        count: usize,
        pool_at: usize,
    },
}

pub struct Model {
    map: memmap2::Mmap,
    dim: usize,
    vocab: Vocab,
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

fn resolve_model_path(dir: &Path) -> PathBuf {
    let v2 = dir.join(MODEL_FILE);
    if v2.exists() {
        return v2;
    }
    let v1 = dir.join(LEGACY_MODEL_FILE);
    if v1.exists() {
        return v1;
    }
    v2
}

impl Model {
    /// Load `<dir>/model.kte2` (falling back to legacy `<dir>/model.kte`).
    pub fn load(dir: &Path) -> Result<Model> {
        let path = resolve_model_path(dir);
        convert::regular(&path)?;
        let f = fs::File::open(&path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
        // SAFETY: the file is only read; Ktesio Build replaces it by rename, never in place.
        let map = unsafe { memmap2::Mmap::map(&f)? };
        let file = ident(&f.metadata()?);
        let b = &map[..];
        let is_v2 = b.len() >= 28 && &b[..4] == MAGIC_V2;
        let is_v1 = b.len() >= 24 && &b[..4] == MAGIC_V1;
        if !is_v1 && !is_v2 {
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
        let corrupt = |why: &str| Error(format!("{}: {why}", path.display()));
        let (vocab, at) = if is_v2 {
            let pool_len = u32_at(b, 24) as usize;
            let index_at = 28usize;
            let index_bytes = n.checked_mul(KTE2_ENTRY_BYTES).ok_or_else(truncated)?;
            let pool_at = index_at
                .checked_add(index_bytes)
                .filter(|&p| p <= b.len())
                .ok_or_else(truncated)?;
            let pool_end = pool_at
                .checked_add(pool_len)
                .filter(|&e| e <= b.len())
                .ok_or_else(truncated)?;
            let pool = &b[pool_at..pool_end];
            // Validate offsets, token ids, and sorted order without allocating.
            let mut prev: Option<&[u8]> = None;
            for i in 0..n {
                let e = index_at + i * KTE2_ENTRY_BYTES;
                let off = u32_at(b, e) as usize;
                let len = u16::from_le_bytes([b[e + 4], b[e + 5]]) as usize;
                let tok_id = u32_at(b, e + 8) as usize;
                if tok_id >= n {
                    return Err(corrupt("a vocabulary token id is out of range"));
                }
                let end = off
                    .checked_add(len)
                    .filter(|&x| x <= pool_len)
                    .ok_or_else(truncated)?;
                let slice = &pool[off..end];
                if let Some(p) = prev
                    && slice < p
                {
                    return Err(corrupt("vocabulary index is not sorted"));
                }
                prev = Some(slice);
            }
            let aligned = pool_end.div_ceil(4).checked_mul(4).ok_or_else(truncated)?;
            if aligned > b.len() {
                return Err(truncated());
            }
            (
                Vocab::Mmap {
                    index_at,
                    count: n,
                    pool_at,
                },
                aligned,
            )
        } else {
            // Legacy KTE1: a vocabulary entry takes at least its two length bytes.
            if n > (b.len() - 24) / 2 {
                return Err(truncated());
            }
            let mut at = 24;
            let mut map_v = HashMap::with_capacity(n);
            for i in 0..n {
                let len = b.get(at..at + 2).ok_or_else(truncated)?;
                let len = u16::from_le_bytes([len[0], len[1]]) as usize;
                at += 2;
                let s = b.get(at..at + len).ok_or_else(truncated)?;
                let s = std::str::from_utf8(s).map_err(|e| Error(e.to_string()))?;
                map_v.insert(s.into(), i as u32);
                at += len;
            }
            (Vocab::Owned(map_v), at.div_ceil(4) * 4)
        };
        let table = n.checked_mul(4).ok_or_else(truncated)?;
        let weights_at = (flags & 2 != 0).then_some(at);
        let mapping_at = (flags & 4 != 0)
            .then(|| at.checked_add(if weights_at.is_some() { table } else { 0 }))
            .flatten();
        let scales_at = mapping_at
            .or(weights_at)
            .map_or(Some(at), |t| t.checked_add(table))
            .ok_or_else(truncated)?;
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

    /// True when the loaded model uses the zero-copy `KTE2` format.
    pub fn is_zero_copy(&self) -> bool {
        matches!(self.vocab, Vocab::Mmap { .. })
    }

    pub(crate) fn lookup(&self, piece: &str) -> Option<u32> {
        match &self.vocab {
            Vocab::Owned(m) => m.get(piece).copied(),
            Vocab::Mmap {
                index_at,
                count,
                pool_at,
            } => {
                let b = &self.map[..];
                let target = piece.as_bytes();
                let mut lo = 0usize;
                let mut hi = *count;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let e = index_at + mid * KTE2_ENTRY_BYTES;
                    let off = u32_at(b, e) as usize;
                    let len = u16::from_le_bytes([b[e + 4], b[e + 5]]) as usize;
                    let s = &b[pool_at + off..pool_at + off + len];
                    match s.cmp(target) {
                        std::cmp::Ordering::Less => lo = mid + 1,
                        std::cmp::Ordering::Greater => hi = mid,
                        std::cmp::Ordering::Equal => return Some(u32_at(b, e + 8)),
                    }
                }
                None
            }
        }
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
    /// Processes 16-byte chunks into 4 independent i32 lanes so LLVM emits
    /// NEON/SSE2/AVX2 vector multiply-add instructions with zero `unsafe`.
    #[inline]
    pub fn dot(a: &[u8], b: &[u8]) -> f32 {
        if a.len() != b.len() || a.len() < 5 {
            return 0.0;
        }
        let sa = f32_at(a, 0);
        let sb = f32_at(b, 0);
        let va = &a[4..];
        let vb = &b[4..];
        let mut s0: i32 = 0;
        let mut s1: i32 = 0;
        let mut s2: i32 = 0;
        let mut s3: i32 = 0;
        let mut ca = va.chunks_exact(16);
        let mut cb = vb.chunks_exact(16);
        for (xa, xb) in ca.by_ref().zip(cb.by_ref()) {
            for i in 0..4 {
                let o = i * 4;
                s0 += (xa[o] as i8 as i32) * (xb[o] as i8 as i32);
                s1 += (xa[o + 1] as i8 as i32) * (xb[o + 1] as i8 as i32);
                s2 += (xa[o + 2] as i8 as i32) * (xb[o + 2] as i8 as i32);
                s3 += (xa[o + 3] as i8 as i32) * (xb[o + 3] as i8 as i32);
            }
        }
        let mut acc = s0 + s1 + s2 + s3;
        for (&x, &y) in ca.remainder().iter().zip(cb.remainder()) {
            acc += (x as i8 as i32) * (y as i8 as i32);
        }
        acc as f32 * sa * sb
    }
}

/// The identity of the model file `spec` names, from one `stat`: device,
/// inode, mtime and length on unix, mtime and length elsewhere. The file is
/// replaced by rename, never in place, so the same identity means the same
/// model. `None` when there is no such file.
pub fn file_id(spec: &str) -> Option<String> {
    let path = resolve_model_path(&model_dir(spec)?);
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
        if has(LEGACY_MODEL_FILE) {
            return Model::load(&dir);
        }
        return Err(not_found());
    }
    // A hub model: `dir` is one checked folder inside ktb's cache. A model
    // that loads needs no lock: `model.kte2` is only ever replaced by rename.
    if has(MODEL_FILE) {
        if let Ok(m) = Model::load(&dir) {
            return Ok(m);
        }
    } else if !has("model.safetensors") && !fetch_ok {
        if has(LEGACY_MODEL_FILE) {
            return Model::load(&dir);
        }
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
        if has(LEGACY_MODEL_FILE) {
            let _ = fs::remove_file(dir.join(MODEL_FILE));
            convert::remove_originals(&dir);
        } else {
            let _ = fs::remove_dir_all(&dir);
        }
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

    /// int-fx8wvh#ac1: `convert_dir` writes zero-copy `KTE2`, `Model::load`
    /// reads both `KTE2` and legacy `KTE1` with identical embeddings, rejects
    /// corrupt/unsorted `KTE2` files, and SIMD `Vector::dot` matches scalar.
    #[test]
    fn kte2_zero_copy_and_legacy_kte1_parity() {
        let d = std::env::temp_dir().join(format!("ktesio-kte2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        tiny_model(&d);
        let m2 = Model::load(&d).unwrap();
        assert!(m2.is_zero_copy());
        assert_eq!(&m2.bytes()[..4], MAGIC_V2);

        // Build an equivalent legacy KTE1 file and confirm identical embeddings.
        let words = [
            "[PAD]", "[UNK]", "parse", "config", "file", "##s", "export", "csv", "money", "pay",
            "##ment", "user", "login",
        ];
        let dim = 8usize;
        let mut raw = Vec::new();
        raw.extend_from_slice(MAGIC_V1);
        for x in [dim as u32, words.len() as u32, words.len() as u32, 2u32] {
            raw.extend_from_slice(&x.to_le_bytes());
        }
        raw.extend_from_slice(&[1u8, 0, 0, 0]);
        for w in words {
            raw.extend_from_slice(&(w.len() as u16).to_le_bytes());
            raw.extend_from_slice(w.as_bytes());
        }
        while raw.len() % 4 != 0 {
            raw.push(0);
        }
        let mut q = Vec::new();
        for i in 0..words.len() {
            let row: Vec<f32> = (0..dim)
                .map(|j| if j == i % dim { 1.0 } else { 0.05 * j as f32 })
                .collect();
            let max = row.iter().fold(0f32, |m, x| m.max(x.abs()));
            let s = max / 127.0;
            raw.extend_from_slice(&s.to_le_bytes());
            q.extend(
                row.iter()
                    .map(|x| (x / s).round().clamp(-127.0, 127.0) as i8 as u8),
            );
        }
        raw.extend_from_slice(&q);
        let d1 = d.join("v1");
        fs::create_dir_all(&d1).unwrap();
        fs::write(d1.join(LEGACY_MODEL_FILE), &raw).unwrap();
        let m1 = Model::load(&d1).unwrap();
        assert!(!m1.is_zero_copy());
        assert_eq!(m1.tokens("Payments config"), m2.tokens("Payments config"));
        assert_eq!(
            m1.embed("parse config files"),
            m2.embed("parse config files")
        );

        // Corrupt KTE2: unsorted index is rejected cleanly.
        let mut bad = m2.bytes().to_vec();
        let e0 = bad[28..40].to_vec();
        let e1 = bad[40..52].to_vec();
        bad[28..40].copy_from_slice(&e1);
        bad[40..52].copy_from_slice(&e0);
        let db = d.join("unsorted");
        fs::create_dir_all(&db).unwrap();
        fs::write(db.join(MODEL_FILE), &bad).unwrap();
        assert!(
            Model::load(&db)
                .err()
                .expect("unsorted")
                .to_string()
                .contains("not sorted")
        );

        // Corrupt KTE2: out-of-range token id is rejected.
        let mut bad_tok = m2.bytes().to_vec();
        bad_tok[36..40].copy_from_slice(&9999u32.to_le_bytes());
        let dt = d.join("badtok");
        fs::create_dir_all(&dt).unwrap();
        fs::write(dt.join(MODEL_FILE), &bad_tok).unwrap();
        assert!(
            Model::load(&dt)
                .err()
                .expect("out of range")
                .to_string()
                .contains("out of range")
        );

        // SIMD Vector::dot matches exact scalar dot across 256-dim and odd dims.
        for dlen in [5usize, 16, 33, 256] {
            let va: Vec<f32> = (0..dlen).map(|i| (i as f32 * 0.37).sin()).collect();
            let vb: Vec<f32> = (0..dlen).map(|i| (i as f32 * 0.73).cos()).collect();
            let qa = Vector::quantize(&va);
            let qb = Vector::quantize(&vb);
            let sa = f32_at(&qa, 0);
            let sb = f32_at(&qb, 0);
            let scalar: i32 = qa[4..]
                .iter()
                .zip(&qb[4..])
                .map(|(&x, &y)| (x as i8 as i32) * (y as i8 as i32))
                .sum();
            let want = scalar as f32 * sa * sb;
            assert!((Vector::dot(&qa, &qb) - want).abs() < 1e-6);
        }
    }
}
