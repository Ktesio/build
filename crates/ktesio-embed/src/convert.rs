//! Fetch a model2vec model from the Hugging Face hub (with the system
//! `curl`, so no HTTP stack ships in the binary) and convert it into the
//! compact `model.kte` file.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::{Error, MAGIC, MODEL_FILE, Result, Scheme};

const FILES: &[&str] = &["config.json", "tokenizer.json", "model.safetensors"];

/// Download `repo` (e.g. `minishlab/potion-base-8M`) into `dir` and convert it.
pub fn fetch(repo: &str, dir: &Path) -> Result<()> {
    if !repo
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        || repo.contains("..")
    {
        return Err(Error(format!("bad model name {repo:?}")));
    }
    fs::create_dir_all(dir)?;
    let base =
        std::env::var("KTESIO_HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into());
    for f in FILES {
        let url = format!("{base}/{repo}/resolve/main/{f}");
        let tmp = dir.join(format!("{f}.part"));
        let st = Command::new("curl")
            .args(["-fsSL", "--retry", "2", "--connect-timeout", "10", "-o"])
            .arg(&tmp)
            .arg(&url)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| Error(format!("curl not available: {e}")))?;
        if !st.status.success() {
            let _ = fs::remove_file(&tmp);
            let msg = String::from_utf8_lossy(&st.stderr);
            return Err(Error(format!("fetch {url}: {}", msg.trim())));
        }
        fs::rename(&tmp, dir.join(f))?;
    }
    convert_dir(dir, dir)
}

fn f16_to_f32(h: u16) -> f32 {
    let s = ((h >> 15) & 1) as u32;
    let e = ((h >> 10) & 0x1f) as u32;
    let m = (h & 0x3ff) as u32;
    let bits = match (e, m) {
        (0, 0) => s << 31,
        (0, _) => {
            // subnormal
            let mut e = 127 - 15 + 1;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            (s << 31) | (e << 23) | ((m & 0x3ff) << 13)
        }
        (31, 0) => (s << 31) | 0x7f80_0000,
        (31, _) => (s << 31) | 0x7fc0_0000,
        _ => (s << 31) | ((e + 127 - 15) << 23) | (m << 13),
    };
    f32::from_bits(bits)
}

struct Tensor<'a> {
    dtype: String,
    shape: Vec<usize>,
    data: &'a [u8],
}

impl Tensor<'_> {
    fn f32s(&self) -> Result<Vec<f32>> {
        let d = self.data;
        Ok(match self.dtype.as_str() {
            "F32" => d
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect(),
            "F16" => d
                .chunks_exact(2)
                .map(|c| f16_to_f32(u16::from_le_bytes([c[0], c[1]])))
                .collect(),
            "BF16" => d
                .chunks_exact(2)
                .map(|c| f32::from_bits((u16::from_le_bytes([c[0], c[1]]) as u32) << 16))
                .collect(),
            "F64" => d
                .chunks_exact(8)
                .map(|c| f64::from_le_bytes(c.try_into().unwrap()) as f32)
                .collect(),
            "I8" => d.iter().map(|&b| b as i8 as f32).collect(),
            t => return Err(Error(format!("unsupported tensor dtype {t}"))),
        })
    }

    fn ints(&self) -> Result<Vec<u32>> {
        let d = self.data;
        Ok(match self.dtype.as_str() {
            "I64" => d
                .chunks_exact(8)
                .map(|c| i64::from_le_bytes(c.try_into().unwrap()) as u32)
                .collect(),
            "I32" => d
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes(c.try_into().unwrap()) as u32)
                .collect(),
            t => return Err(Error(format!("unsupported mapping dtype {t}"))),
        })
    }
}

fn tensors(bytes: &[u8]) -> Result<Vec<(String, Tensor<'_>)>> {
    if bytes.len() < 8 {
        return Err(Error("safetensors: too short".into()));
    }
    let n = u64::from_le_bytes(bytes[..8].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(
        bytes
            .get(8..8 + n)
            .ok_or_else(|| Error("safetensors: bad header".into()))?,
    )
    .map_err(|e| Error(format!("safetensors header: {e}")))?;
    let data = &bytes[8 + n..];
    let mut out = Vec::new();
    for (name, t) in header.as_object().into_iter().flatten() {
        if name == "__metadata__" {
            continue;
        }
        let off = t["data_offsets"].as_array().cloned().unwrap_or_default();
        let (b, e) = (
            off.first().and_then(Value::as_u64).unwrap_or(0) as usize,
            off.get(1).and_then(Value::as_u64).unwrap_or(0) as usize,
        );
        out.push((
            name.clone(),
            Tensor {
                dtype: t["dtype"].as_str().unwrap_or("").into(),
                shape: t["shape"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .map(|x| x as usize)
                    .collect(),
                data: data
                    .get(b..e)
                    .ok_or_else(|| Error(format!("safetensors: {name} out of range")))?,
            },
        ));
    }
    Ok(out)
}

/// Convert a model2vec folder (`model.safetensors`, `tokenizer.json`) in
/// `src` into `dst/model.kte`, then remove the originals when `src == dst`.
pub fn convert_dir(src: &Path, dst: &Path) -> Result<()> {
    let tok: Value = serde_json::from_slice(&fs::read(src.join("tokenizer.json"))?)
        .map_err(|e| Error(format!("tokenizer.json: {e}")))?;
    let model = &tok["model"];
    let scheme = match model["type"].as_str() {
        Some("WordPiece") => Scheme::WordPiece,
        Some("Unigram") => Scheme::Unigram,
        t => return Err(Error(format!("unsupported tokenizer {t:?}"))),
    };
    // Vocabulary in id order.
    let mut vocab: Vec<(u32, String)> = match scheme {
        Scheme::WordPiece => model["vocab"]
            .as_object()
            .ok_or_else(|| Error("tokenizer.json: no vocab".into()))?
            .iter()
            .filter_map(|(k, v)| Some((v.as_u64()? as u32, k.clone())))
            .collect(),
        Scheme::Unigram => model["vocab"]
            .as_array()
            .ok_or_else(|| Error("tokenizer.json: no vocab".into()))?
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i as u32, p.get(0)?.as_str()?.to_string())))
            .collect(),
    };
    vocab.sort_unstable_by_key(|(i, _)| *i);
    let n = vocab.len();
    let unk = match scheme {
        Scheme::WordPiece => model["unk_token"]
            .as_str()
            .and_then(|u| vocab.iter().find(|(_, w)| w == u).map(|(i, _)| *i)),
        Scheme::Unigram => model["unk_id"].as_u64().map(|x| x as u32),
    };
    let lowercase = tok["normalizer"]["lowercase"].as_bool().unwrap_or(false)
        || tok["normalizer"]["normalizers"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x["type"] == "Lowercase"));

    let bytes = fs::read(src.join("model.safetensors"))?;
    let ts = tensors(&bytes)?;
    let find = |want: &[&str]| {
        ts.iter()
            .find(|(k, _)| want.contains(&k.as_str()))
            .map(|(_, t)| t)
    };
    let emb = find(&["embeddings", "embedding", "embeddings.weight"])
        .ok_or_else(|| Error("safetensors: no embeddings tensor".into()))?;
    let [rows, dim] = emb.shape[..] else {
        return Err(Error("embeddings must be 2-D".into()));
    };
    let vals = emb.f32s()?;
    let weights = find(&["weights"]).map(|t| t.f32s()).transpose()?;
    let mapping = find(&["mapping"]).map(|t| t.ints()).transpose()?;
    if mapping.is_none() && rows < n {
        return Err(Error(format!("{rows} rows for {n} tokens and no mapping")));
    }

    let mut out = Vec::with_capacity(32 + n * 12 + rows * (dim + 4));
    out.extend_from_slice(MAGIC);
    for x in [dim as u32, n as u32, rows as u32, unk.map_or(0, |u| u + 1)] {
        out.extend_from_slice(&x.to_le_bytes());
    }
    let flags = u8::from(lowercase)
        | if weights.is_some() { 2 } else { 0 }
        | if mapping.is_some() { 4 } else { 0 };
    out.extend_from_slice(&[flags, scheme as u8, 0, 0]);
    for (_, w) in &vocab {
        let w = w.as_bytes();
        let len = w.len().min(u16::MAX as usize);
        out.extend_from_slice(&(len as u16).to_le_bytes());
        out.extend_from_slice(&w[..len]);
    }
    while out.len() % 4 != 0 {
        out.push(0);
    }
    if let Some(w) = &weights {
        for i in 0..n {
            out.extend_from_slice(&w.get(i).copied().unwrap_or(1.0).to_le_bytes());
        }
    }
    if let Some(m) = &mapping {
        for i in 0..n {
            out.extend_from_slice(
                &m.get(i)
                    .copied()
                    .unwrap_or(0)
                    .min(rows as u32 - 1)
                    .to_le_bytes(),
            );
        }
    }
    let mut q = Vec::with_capacity(rows * dim);
    for r in 0..rows {
        let row = &vals[r * dim..(r + 1) * dim];
        let max = row.iter().fold(0f32, |m, x| m.max(x.abs()));
        let s = if max > 0.0 { max / 127.0 } else { 1.0 };
        out.extend_from_slice(&s.to_le_bytes());
        q.extend(
            row.iter()
                .map(|x| (x / s).round().clamp(-127.0, 127.0) as i8 as u8),
        );
    }
    out.extend_from_slice(&q);
    fs::create_dir_all(dst)?;
    let tmp = dst.join(format!("{MODEL_FILE}.tmp{}", std::process::id()));
    fs::write(&tmp, &out)?;
    fs::rename(&tmp, dst.join(MODEL_FILE))?;
    if src == dst {
        for f in FILES {
            let _ = fs::remove_file(src.join(f));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::f16_to_f32;

    #[test]
    fn halves() {
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xc000), -2.0);
        assert!((f16_to_f32(0x3555) - 0.33325).abs() < 1e-4);
        assert_eq!(f16_to_f32(0), 0.0);
    }
}
