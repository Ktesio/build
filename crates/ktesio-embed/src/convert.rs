//! Fetch a model2vec model from the Hugging Face hub (with the system
//! `curl`, so no HTTP stack ships in the binary) and convert it into the
//! compact `model.kte` file.

use std::fs::{self, File, TryLockError};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{Error, MAGIC_V2, MODEL_FILE, Result, Scheme};

const FILES: &[&str] = &["config.json", "tokenizer.json", "model.safetensors"];

/// The largest model file fetched or read: the default model's weights are
/// about 30 MB, the largest potion models about 130 MB.
pub const MAX_FILE_BYTES: u64 = 1 << 30;
/// The largest `tokenizer.json` read: it is parsed into a JSON tree several
/// times its size. The default model's is under 1 MB.
pub const MAX_TOKENIZER_BYTES: u64 = 64 << 20;
/// The most values a tensor may widen to as f32s (1 GiB of them), so an i8
/// file under the cap cannot grow to four times its size in memory.
const MAX_VALUES: usize = (MAX_FILE_BYTES / 4) as usize;
/// The full limits' `--max-time` and `--retry-max-time`, in seconds: how long
/// one try may take, and how long after the first one a retry may start.
const TRY_S: u64 = 600;
/// How long a ktb waits for another one fetching the same model with the
/// full limits: longer than the fetch can take. A last try that starts just
/// in time makes a file two tries long; and a minute to convert them.
pub(crate) const FETCH_WAIT: Duration = Duration::from_secs(2 * TRY_S * FILES.len() as u64 + 60);

/// How hard [`crate::open_with`] may try to fetch a hub model it does not
/// have yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// Never fetch: load what is there.
    No,
    /// For a sync another command runs first (pack, recall, plan, verify,
    /// check, import): one try per file, 3 s to connect, 30 s a file, and no
    /// wait for another ktb's fetch, so a dead network costs about 3 s.
    Quick,
    /// For `ktb sync`, MCP sync and `ktb init`: three tries per file, 10 s
    /// to connect, 600 s a try and no retry after that, a try given up once
    /// it stalls for 30 s, and up to [`FETCH_WAIT`] for another ktb's fetch.
    Full,
}

impl Fetch {
    /// curl's limits for one file. Its `--max-time` is one try's: only
    /// `--retry-max-time` keeps three tries from taking three times that.
    fn curl_limits(self) -> Vec<String> {
        let all = match self {
            Fetch::Quick => "--retry 0 --connect-timeout 3 --max-time 30".into(),
            Fetch::No | Fetch::Full => format!(
                "--retry 2 --connect-timeout 10 --max-time {TRY_S} --retry-max-time {TRY_S} --speed-limit 1024 --speed-time 30"
            ),
        };
        all.split(' ').map(str::to_string).collect()
    }

    /// How long to wait for another ktb fetching the same model.
    pub(crate) fn wait(self) -> Duration {
        match self {
            Fetch::Quick => Duration::ZERO,
            Fetch::No | Fetch::Full => FETCH_WAIT,
        }
    }
}

/// The OS lock on one hub model's cache folder, held while that folder is
/// written or removed, so two ktb starting at once never clobber or delete
/// each other's files. Its file, `.locks/<folder>` beside the folder, is
/// never removed: the OS lets go when the holder exits, however it exits.
/// A hub folder's name never starts with `.`, so no model is named `.locks`.
pub(crate) struct FetchLock {
    _file: File,
}

impl FetchLock {
    /// Wait for the lock on `dir`, polling every 50 ms for up to `wait`.
    pub(crate) fn take(dir: &Path, wait: Duration) -> Result<FetchLock> {
        let bad = || Error(format!("{}: not a model cache folder", dir.display()));
        let name = dir.file_name().ok_or_else(bad)?;
        let locks = dir.parent().ok_or_else(bad)?.join(".locks");
        fs::create_dir_all(&locks)?;
        let path = locks.join(name);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(Error(format!(
                "{}: is a symlink; remove it",
                path.display()
            )));
        }
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| Error(format!("{}: {e}", path.display())))?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(FetchLock { _file: file }),
                Err(TryLockError::WouldBlock) if start.elapsed() < wait => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(Error(format!(
                        "{}: another ktb is still fetching this model",
                        dir.display()
                    )));
                }
                Err(TryLockError::Error(e)) => {
                    return Err(Error(format!("{}: {e}", path.display())));
                }
            }
        }
    }
}

/// Download `repo` (e.g. `minishlab/potion-base-8M`) into `dir`, convert it
/// and remove the downloaded files, under the folder's fetch lock, with the
/// full limits.
pub fn fetch(repo: &str, dir: &Path) -> Result<()> {
    check_name(repo)?;
    let _lock = FetchLock::take(dir, Fetch::Full.wait())?;
    download(repo, dir, Fetch::Full)
}

/// [`fetch`] for a caller that holds the folder's [`FetchLock`]. Each file
/// is fetched to `<file>.part.<pid>`; a failed one removes only its own.
/// Temp files another process left are removed first: no live ktb writes
/// one without the lock, so they are a killed fetch's.
pub(crate) fn download(repo: &str, dir: &Path, how: Fetch) -> Result<()> {
    fs::create_dir_all(dir)?;
    remove_parts(dir);
    let base =
        std::env::var("KTESIO_HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into());
    for f in FILES {
        let url = format!("{base}/{repo}/resolve/main/{f}");
        let tmp = dir.join(format!("{f}.part.{}", std::process::id()));
        // https only (file:// for local mirrors and tests), on redirects too,
        // bounded in size and time, as `ktb update` fetches.
        let st = Command::new("curl")
            .args([
                "--proto",
                "=https,file",
                "--proto-redir",
                "=https",
                "--max-filesize",
            ])
            .arg(MAX_FILE_BYTES.to_string())
            .arg("-fsSL")
            .args(how.curl_limits())
            .arg("-o")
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
        // curl enforces --max-filesize up front only when the size is announced.
        let len = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > MAX_FILE_BYTES {
            let _ = fs::remove_file(&tmp);
            return Err(Error(format!(
                "fetch {url}: over the {MAX_FILE_BYTES}-byte limit for a model file"
            )));
        }
        fs::rename(&tmp, dir.join(f))?;
    }
    convert_dir(dir, dir)?;
    remove_originals(dir);
    Ok(())
}

/// A hub name stays one folder of the cache: no `..`, no path separator
/// but the `/` that becomes `--`.
pub(crate) fn check_name(repo: &str) -> Result<()> {
    // An empty name would be the cache folder itself.
    if repo.is_empty()
        || !repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        || repo.contains("..")
    {
        return Err(Error(format!("bad model name {repo:?}")));
    }
    Ok(())
}

/// Remove the model2vec files `fetch` downloaded into a cache folder once
/// `model.kte` is written. Never called on a folder the user named.
pub(crate) fn remove_originals(dir: &Path) {
    for f in FILES {
        let _ = fs::remove_file(dir.join(f));
    }
}

/// Remove the `<file>.part.<pid>` temp files in a cache folder. Called
/// only under the folder's [`FetchLock`].
fn remove_parts(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if FILES.iter().any(|f| part_of(&name, f)) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Is `name` a temp file of `f`: `<f>.part.<digits>`.
fn part_of(name: &str, f: &str) -> bool {
    name.strip_prefix(f)
        .and_then(|r| r.strip_prefix(".part."))
        .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// Refuse anything but a regular file (after symlinks), before it is opened:
/// a device such as `/dev/zero` never ends and a FIFO blocks the open.
/// A symlink to a regular file is fine, as in a Hugging Face snapshot folder.
pub(crate) fn regular(path: &Path) -> Result<u64> {
    let meta = fs::metadata(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(Error(format!("{}: not a regular file", path.display())));
    }
    Ok(meta.len())
}

/// Read a model file of at most `cap` bytes: a larger one is refused before
/// it is read, and the read stops at the cap if the file grows meanwhile.
fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>> {
    let over = || {
        Error(format!(
            "{}: over the {cap}-byte limit for this model file",
            path.display()
        ))
    };
    if regular(path)? > cap {
        return Err(over());
    }
    let mut buf = Vec::new();
    fs::File::open(path)?.take(cap + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > cap {
        return Err(over());
    }
    Ok(buf)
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
        let width = match self.dtype.as_str() {
            "F64" => 8,
            "F32" => 4,
            "F16" | "BF16" => 2,
            _ => 1,
        };
        if d.len() / width > MAX_VALUES {
            return Err(Error(format!(
                "a {} tensor of {} values, over the limit of {MAX_VALUES}",
                self.dtype,
                d.len() / width
            )));
        }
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
    let end = usize::try_from(u64::from_le_bytes(bytes[..8].try_into().unwrap()))
        .ok()
        .and_then(|n| n.checked_add(8))
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| Error("safetensors: bad header".into()))?;
    let header: Value = serde_json::from_slice(&bytes[8..end])
        .map_err(|e| Error(format!("safetensors header: {e}")))?;
    let data = &bytes[end..];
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
/// `src` into `dst/model.kte`. The originals are kept. A model that does not
/// fit its own shapes is an error, never a panic.
pub fn convert_dir(src: &Path, dst: &Path) -> Result<()> {
    let tok: Value = serde_json::from_slice(&read_capped(
        &src.join("tokenizer.json"),
        MAX_TOKENIZER_BYTES,
    )?)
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
        Scheme::Unigram => model["unk_id"].as_u64().and_then(|x| u32::try_from(x).ok()),
    }
    .filter(|&u| (u as usize) < n);
    let lowercase = tok["normalizer"]["lowercase"].as_bool().unwrap_or(false)
        || tok["normalizer"]["normalizers"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x["type"] == "Lowercase"));

    let bytes = read_capped(&src.join("model.safetensors"), MAX_FILE_BYTES)?;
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
    if rows == 0 || dim == 0 || rows.checked_mul(dim) != Some(vals.len()) {
        return Err(Error(format!(
            "embeddings: shape [{rows}, {dim}] does not fit its {} values",
            vals.len()
        )));
    }
    let fits = |what: &str, x: usize| {
        u32::try_from(x).map_err(|_| Error(format!("{what}: {x} is too large")))
    };
    let header = [
        fits("dimensions", dim)?,
        fits("vocabulary", n)?,
        fits("rows", rows)?,
        unk.map_or(0, |u| u + 1),
    ];
    let weights = find(&["weights"]).map(|t| t.f32s()).transpose()?;
    let mapping = find(&["mapping"]).map(|t| t.ints()).transpose()?;
    if mapping.is_none() && rows < n {
        return Err(Error(format!("{rows} rows for {n} tokens and no mapping")));
    }

    // Build KTE2 zero-copy sorted vocabulary index + string pool.
    let mut entries: Vec<(u32, &str)> = Vec::with_capacity(n);
    for (idx, (_, w)) in vocab.iter().enumerate() {
        // A longer piece is cut on a char boundary, so the file stays UTF-8.
        let mut len = w.len().min(u16::MAX as usize);
        while !w.is_char_boundary(len) {
            len -= 1;
        }
        entries.push((idx as u32, &w[..len]));
    }
    entries.sort_unstable_by(|a, b| a.1.as_bytes().cmp(b.1.as_bytes()).then(a.0.cmp(&b.0)));
    let mut pool = Vec::with_capacity(entries.iter().map(|(_, s)| s.len()).sum());
    let mut index = Vec::with_capacity(n * 12);
    for (tok_id, s) in &entries {
        let off = fits("vocabulary pool", pool.len())?;
        pool.extend_from_slice(s.as_bytes());
        index.extend_from_slice(&off.to_le_bytes());
        index.extend_from_slice(&(s.len() as u16).to_le_bytes());
        index.extend_from_slice(&0u16.to_le_bytes());
        index.extend_from_slice(&tok_id.to_le_bytes());
    }
    let pool_len = fits("vocabulary pool", pool.len())?;

    let mut out = Vec::with_capacity(32 + index.len() + pool.len() + rows * (dim + 4));
    out.extend_from_slice(MAGIC_V2);
    for x in header {
        out.extend_from_slice(&x.to_le_bytes());
    }
    let flags = u8::from(lowercase)
        | if weights.is_some() { 2 } else { 0 }
        | if mapping.is_some() { 4 } else { 0 };
    out.extend_from_slice(&[flags, scheme as u8, 0, 0]);
    out.extend_from_slice(&pool_len.to_le_bytes());
    out.extend_from_slice(&index);
    out.extend_from_slice(&pool);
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{FETCH_WAIT, FILES, Fetch, FetchLock, f16_to_f32, part_of};

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-6215cs#ac2: a waiter outlasts the longest fetch. curl starts a
    /// retry until `--retry-max-time`, and each try may run `--max-time`.
    #[test]
    fn a_waiter_outlasts_a_full_fetch() {
        let limits = Fetch::Full.curl_limits();
        let secs = |flag: &str| -> u64 {
            let at = limits.iter().position(|a| a == flag).unwrap();
            limits[at + 1].parse().unwrap()
        };
        let file = secs("--retry-max-time") + secs("--max-time");
        assert!(Duration::from_secs(file * FILES.len() as u64) < FETCH_WAIT);
    }

    /// int-gr9eha#ac6: a second ktb waits for the holder's lock, gives up
    /// after its own wait with an error that says why, and gets the lock once
    /// the holder lets go.
    #[test]
    fn a_waiter_gives_up_after_its_wait() {
        let tmp = Tmp(std::env::temp_dir().join(format!("ktb-lock-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&tmp.0);
        let dir = tmp.0.join("org--model");
        let held = FetchLock::take(&dir, Duration::ZERO).expect("free lock");
        let start = Instant::now();
        let err = FetchLock::take(&dir, Duration::from_millis(200))
            .err()
            .expect("held lock")
            .to_string();
        assert!(err.contains("another ktb is still fetching"), "{err}");
        assert!(start.elapsed() >= Duration::from_millis(200));
        drop(held);
        FetchLock::take(&dir, Duration::ZERO).expect("freed lock");
        assert!(tmp.0.join(".locks/org--model").is_file());
    }

    #[test]
    fn temp_names_carry_a_pid() {
        assert!(part_of("config.json.part.123", "config.json"));
        assert!(
            !part_of("config.json.part", "config.json"),
            "an older build's"
        );
        assert!(!part_of("config.json.part.", "config.json"));
        assert!(!part_of("config.json.part.12x", "config.json"));
        assert!(!part_of("config.json", "config.json"));
    }

    #[test]
    fn halves() {
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xc000), -2.0);
        assert!((f16_to_f32(0x3555) - 0.33325).abs() < 1e-4);
        assert_eq!(f16_to_f32(0), 0.0);
    }
}
