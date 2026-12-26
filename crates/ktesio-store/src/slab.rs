//! Contiguous memory-mapped quantized vector slab at `.ktesio/cache/vectors.slab`.
//!
//! Format (little-endian):
//! - `[0..8]`: magic `b"KTVS1\0\0\0"`
//! - `[8..16]`: `generation: u64` (must match `meta['gen']` in `index.db`)
//! - `[16..20]`: `stride: u32` (byte length of each quantized vector, `4 + dim`)
//! - `[20..24]`: `count: u32` (number of vectors)
//! - `[24 .. 24 + 8 * count]`: sorted `hashes: [i64; count]`
//! - `[vec_at .. vec_at + stride * count]`: contiguous vector bytes
//! - `[end - 8 .. end]`: `xxh3_64` checksum over all preceding bytes

use std::fs;
use std::path::{Path, PathBuf};

use memmap2::Mmap;
use rusqlite::Connection;
use xxhash_rust::xxh3::xxh3_64;

const MAGIC: &[u8; 8] = b"KTVS1\0\0\0";
const HEADER: usize = 24;
const FOOTER: usize = 8;
const SLAB_FILE: &str = "vectors.slab";
const TMP_PREFIX: &str = "vectors.slab.tmp.";
/// Hard cap on slab size (256 MiB) so a corrupted or planted file cannot exhaust RAM.
const MAX_SLAB_BYTES: u64 = 256 * 1024 * 1024;

/// A validated, read-only memory-mapped vector slab.
pub struct VectorSlab {
    map: Mmap,
    count: usize,
    stride: usize,
    vec_at: usize,
}

impl VectorSlab {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline]
    fn hash_at(&self, i: usize) -> i64 {
        let off = HEADER + i * 8;
        i64::from_le_bytes(self.map[off..off + 8].try_into().expect("8 bytes"))
    }

    #[inline]
    fn vec_at(&self, i: usize) -> &[u8] {
        let off = self.vec_at + i * self.stride;
        &self.map[off..off + self.stride]
    }

    /// Binary-search for vector hash `h` in O(log N) directly over mmap'd memory.
    #[inline]
    pub fn get(&self, h: i64) -> Option<&[u8]> {
        let mut lo = 0usize;
        let mut hi = self.count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.hash_at(mid).cmp(&h) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(self.vec_at(mid)),
            }
        }
        None
    }

    /// Sequential cache-friendly iterator over `(hash, vector_bytes)`.
    pub fn iter(&self) -> impl Iterator<Item = (i64, &[u8])> {
        (0..self.count).map(move |i| (self.hash_at(i), self.vec_at(i)))
    }
}

pub(crate) fn slab_path(db_path: &Path) -> Option<PathBuf> {
    Some(db_path.parent()?.join(SLAB_FILE))
}

fn is_symlink(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn sweep_temps(dir: &Path) {
    if let Ok(rd) = fs::read_dir(dir) {
        for ent in rd.flatten() {
            if ent
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(TMP_PREFIX))
            {
                let _ = fs::remove_file(ent.path());
            }
        }
    }
}

/// Open and validate `.ktesio/cache/vectors.slab` for `generation`.
/// Any missing, stale, symlinked, truncated, or corrupt slab returns `None`
/// so callers seamlessly fall back to SQLite `emb`.
pub(crate) fn open(db_path: &Path, generation: u64) -> Option<VectorSlab> {
    let path = slab_path(db_path)?;
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SLAB_BYTES {
        return None;
    }
    let f = fs::File::open(&path).ok()?;
    // SAFETY: slab files are written via temp file + atomic rename, never mutated in place.
    let map = unsafe { Mmap::map(&f).ok()? };
    let b = &map[..];
    if b.len() < HEADER + FOOTER || &b[..8] != MAGIC {
        return None;
    }
    let file_gen = u64::from_le_bytes(b[8..16].try_into().ok()?);
    if file_gen != generation {
        return None;
    }
    let stride = u32::from_le_bytes(b[16..20].try_into().ok()?) as usize;
    let count = u32::from_le_bytes(b[20..24].try_into().ok()?) as usize;
    if stride < 5 || count == 0 {
        return None;
    }
    let hashes_bytes = count.checked_mul(8)?;
    let vec_at = HEADER.checked_add(hashes_bytes)?;
    let vecs_bytes = count.checked_mul(stride)?;
    let body_len = vec_at.checked_add(vecs_bytes)?;
    if body_len.checked_add(FOOTER)? != b.len() {
        return None;
    }
    let want_sum = u64::from_le_bytes(b[body_len..].try_into().ok()?);
    if xxh3_64(&b[..body_len]) != want_sum {
        return None;
    }
    Some(VectorSlab {
        map,
        count,
        stride,
        vec_at,
    })
}

/// Rebuild `.ktesio/cache/vectors.slab` from SQLite `emb` atomically.
/// Best-effort: returns `false` on read-only cache, empty `emb`, or mixed dimensions.
pub(crate) fn rebuild(conn: &Connection, db_path: &Path, generation: u64) -> bool {
    let Some(path) = slab_path(db_path) else {
        return false;
    };
    let Some(dir) = path.parent() else {
        return false;
    };
    if is_symlink(dir) || is_symlink(&path) {
        return false;
    }
    sweep_temps(dir);

    let mut st = match conn.prepare("SELECT h, v FROM emb ORDER BY h") {
        Ok(s) => s,
        Err(_) => return false,
    };
    let mut rows = match st.query([]) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let mut hashes: Vec<i64> = Vec::new();
    let mut vecs: Vec<u8> = Vec::new();
    let mut stride: Option<usize> = None;
    while let Ok(Some(r)) = rows.next() {
        let Ok(h) = r.get::<_, i64>(0) else {
            return false;
        };
        let Some(v) = r.get_ref(1).ok().and_then(|v| v.as_blob().ok()) else {
            return false;
        };
        if v.len() < 5 {
            return false;
        }
        match stride {
            Some(s) if s != v.len() => return false,
            None => stride = Some(v.len()),
            _ => {}
        }
        hashes.push(h);
        vecs.extend_from_slice(v);
    }
    let (Some(stride), count) = (stride, hashes.len()) else {
        let _ = fs::remove_file(&path);
        return false;
    };
    let total = HEADER + count * 8 + vecs.len() + FOOTER;
    if total as u64 > MAX_SLAB_BYTES {
        return false;
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&generation.to_le_bytes());
    out.extend_from_slice(&(stride as u32).to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    for h in &hashes {
        out.extend_from_slice(&h.to_le_bytes());
    }
    out.extend_from_slice(&vecs);
    let sum = xxh3_64(&out);
    out.extend_from_slice(&sum.to_le_bytes());

    let tmp = dir.join(format!("{TMP_PREFIX}{}", std::process::id()));
    if fs::write(&tmp, &out).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// int-fx8wvh#ac2: contiguous mmap'd vector slab stores quantized embeddings,
    /// supports O(log N) lookup and sequential scan, invalidates on generation
    /// bump or corruption, rejects symlinks, and sweeps leftover temp files.
    #[test]
    fn vector_slab_roundtrip_invalidation_and_safety() {
        let d = std::env::temp_dir().join(format!("ktesio-slab-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _rm = Tmp(d.clone());
        let store = Store::open(&d).unwrap();
        assert!(store.open_vector_slab().is_none());
        assert!(!store.sync_vector_slab(), "empty emb writes no slab");

        // Insert vectors in unsorted hash order.
        let v1 = vec![0u8, 0, 128, 63, 10, 20, 30, 40];
        let v2 = vec![0u8, 0, 128, 63, 50, 60, 70, 80];
        let v3 = vec![0u8, 0, 128, 63, 1, 2, 3, 4];
        store
            .conn
            .execute(
                "INSERT INTO emb(h, v) VALUES (30, ?1), (-5, ?2), (10, ?3)",
                (&v1, &v2, &v3),
            )
            .unwrap();
        let stale_tmp = d.join(".ktesio/cache/vectors.slab.tmp.99999");
        fs::write(&stale_tmp, b"leftover").unwrap();

        assert!(store.sync_vector_slab());
        assert!(!stale_tmp.exists(), "stale temp swept");
        let slab = store.open_vector_slab().expect("slab opens");
        assert_eq!(slab.len(), 3);
        assert!(!slab.is_empty());
        assert_eq!(slab.get(-5), Some(v2.as_slice()));
        assert_eq!(slab.get(10), Some(v3.as_slice()));
        assert_eq!(slab.get(30), Some(v1.as_slice()));
        assert_eq!(slab.get(99), None);
        let pairs: Vec<(i64, Vec<u8>)> = slab.iter().map(|(h, v)| (h, v.to_vec())).collect();
        assert_eq!(pairs, vec![(-5, v2), (10, v3), (30, v1)]);
        drop(slab);

        // Corrupt slab returns None (fallback to SQLite).
        let sp = slab_path(&store.path).unwrap();
        let mut bytes = fs::read(&sp).unwrap();
        bytes[30] ^= 0xff;
        fs::write(&sp, &bytes).unwrap();
        assert!(store.open_vector_slab().is_none());

        // Rebuild restores it; generation bump invalidates it.
        assert!(store.sync_vector_slab());
        assert!(store.open_vector_slab().is_some());
        store.bump_generation().unwrap();
        assert!(store.open_vector_slab().is_none());
        assert!(store.sync_vector_slab());
        assert!(store.open_vector_slab().is_some());

        // In-memory store never uses a slab.
        let mem = Store::memory().unwrap();
        assert!(mem.open_vector_slab().is_none());
        assert!(!mem.sync_vector_slab());
    }
}
