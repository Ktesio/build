//! Per-kind binary record cache under `.ktesio/cache/records-<kind>`.
//!
//! Format (all integers little-endian):
//! - Header: magic `b"KTBRECS\0"` (8 B), format version (`u32`),
//!   `ktb` version (`str`), `.ktesio/installed` bytes (`str`),
//!   write timestamp (`u64` secs, `u32` nanos), entry count (`u32`).
//! - Index table: for each entry, stat fields (`name`, `len`, `modified`,
//!   `ino`, `changed`) plus `(payload_offset, payload_len)` into Payloads.
//! - Supersedes table: only entries with non-empty `supersedes`, holding
//!   `(id, created, supersedes)` so `recall <id>` does not decode other records.
//! - Payloads: concatenated serialized `Record`s.
//! - Footer: 64-bit FNV-1a checksum over all preceding bytes.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::record::{Entry, KTESIO_DIR, Kind, Meta, Record, write_atomic};

const MAGIC: &[u8; 8] = b"KTBRECS\0";
const FORMAT_VERSION: u32 = 1;
/// Hard ceiling on a single kind's cache file; anything larger is ignored on
/// read and skipped on write so a corrupt or planted file cannot exhaust RAM.
pub(crate) const MAX_CACHE_FILE: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct CachedEntry {
    pub(crate) name: String,
    pub(crate) len: u64,
    pub(crate) modified: SystemTime,
    pub(crate) ino: u64,
    pub(crate) changed: (i64, i64),
    payload_offset: u32,
    payload_len: u32,
}

impl CachedEntry {
    pub(crate) fn matches(&self, e: &Entry) -> bool {
        self.name == e.name
            && self.len == e.len
            && e.modified == Some(self.modified)
            && self.ino == e.ino
            && self.changed == e.changed
    }
}

#[derive(Debug)]
pub(crate) struct SupersedeRow {
    pub(crate) id: String,
    pub(crate) created: String,
    pub(crate) supersedes: Vec<String>,
}

pub(crate) struct DiskCache {
    pub(crate) written_secs: u64,
    pub(crate) written_nanos: u32,
    pub(crate) entries: Vec<CachedEntry>,
    pub(crate) supersedes: Vec<SupersedeRow>,
    payloads: Vec<u8>,
}

impl DiskCache {
    pub(crate) fn decode_record(&self, e: &CachedEntry) -> Option<Record> {
        let start = e.payload_offset as usize;
        let end = start.checked_add(e.payload_len as usize)?;
        let slice = self.payloads.get(start..end)?;
        let mut r = Reader::new(slice);
        let rec = decode_rec(&mut r)?;
        r.eof().then_some(rec)
    }
}

fn cache_dir(root: &Path) -> PathBuf {
    root.join(KTESIO_DIR).join("cache")
}

fn cache_path(root: &Path, k: Kind) -> PathBuf {
    cache_dir(root).join(format!("records-{}", k.as_str()))
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Read and verify `.ktesio/cache/records-<kind>`. Any mismatch, symlink,
/// truncation, corruption or size-limit breach returns `None` cleanly.
pub(crate) fn read(root: &Path, k: Kind, stamp_text: &str) -> Option<DiskCache> {
    if !is_real_dir(&root.join(KTESIO_DIR)) || !is_real_dir(&cache_dir(root)) {
        return None;
    }
    let path = cache_path(root, k);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_CACHE_FILE {
        return None;
    }
    #[cfg(unix)]
    let dev_ino = {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    };
    #[cfg(not(unix))]
    let dev_ino = None;
    let buf = crate::util::read_regular_file(&path, MAX_CACHE_FILE, meta.len(), dev_ino).ok()?;
    decode_file(&buf, stamp_text)
}

fn decode_file(buf: &[u8], stamp_text: &str) -> Option<DiskCache> {
    if buf.len() < MAGIC.len() + 8 {
        return None;
    }
    let body_len = buf.len() - 8;
    let expected = u64::from_le_bytes(buf[body_len..].try_into().ok()?);
    if fnv1a(&buf[..body_len]) != expected {
        return None;
    }
    let mut r = Reader::new(&buf[..body_len]);
    if r.take_bytes(8)? != MAGIC {
        return None;
    }
    if r.read_u32()? != FORMAT_VERSION {
        return None;
    }
    if r.read_str()? != crate::VERSION {
        return None;
    }
    if r.read_str()? != stamp_text {
        return None;
    }
    let written_secs = r.read_u64()?;
    let written_nanos = r.read_u32()?;
    if written_nanos >= 1_000_000_000 {
        return None;
    }
    let entry_count = r.read_u32()? as usize;
    // Sanity bound before allocating from an untrusted file (each index row is at least 56 bytes).
    if entry_count > (r.buf.len() - r.pos) / 56 {
        return None;
    }
    let mut entries = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        let name = r.read_string()?;
        let len = r.read_u64()?;
        let m_secs = r.read_u64()?;
        let m_nanos = r.read_u32()?;
        if m_nanos >= 1_000_000_000 {
            return None;
        }
        let ino = r.read_u64()?;
        let c_secs = r.read_i64()?;
        let c_nanos = r.read_i64()?;
        let payload_offset = r.read_u32()?;
        let payload_len = r.read_u32()?;
        let modified = SystemTime::UNIX_EPOCH.checked_add(Duration::new(m_secs, m_nanos))?;
        entries.push(CachedEntry {
            name,
            len,
            modified,
            ino,
            changed: (c_secs, c_nanos),
            payload_offset,
            payload_len,
        });
    }
    let sup_count = r.read_u32()? as usize;
    if sup_count > entry_count {
        return None;
    }
    let mut supersedes = Vec::with_capacity(sup_count);
    for _ in 0..sup_count {
        let id = r.read_string()?;
        let created = r.read_string()?;
        let sups = r.read_str_vec()?;
        supersedes.push(SupersedeRow {
            id,
            created,
            supersedes: sups,
        });
    }
    let payloads_len = r.read_u32()? as usize;
    let payloads = r.take_bytes(payloads_len)?.to_vec();
    if !r.eof() {
        return None;
    }
    for e in &entries {
        let end = (e.payload_offset as usize).checked_add(e.payload_len as usize)?;
        if end > payloads.len() {
            return None;
        }
    }
    Some(DiskCache {
        written_secs,
        written_nanos,
        entries,
        supersedes,
        payloads,
    })
}

/// Write `.ktesio/cache/records-<kind>` atomically, best-effort. Never fails a
/// read command (read-only checkout, full disk, or symlinked cache are ignored).
/// `snapshot_at` must be captured *before* `stamp()` so files mutated after the
/// snapshot cannot appear older than the cache write timestamp.
pub(crate) fn write(
    root: &Path,
    k: Kind,
    stamp_text: &str,
    snapshot_at: SystemTime,
    items: &[(Entry, Record)],
) {
    let ktesio = root.join(KTESIO_DIR);
    if !is_real_dir(&ktesio) {
        return;
    }
    let cdir = cache_dir(root);
    match fs::symlink_metadata(&cdir) {
        Ok(m) if !m.file_type().is_symlink() && m.is_dir() => {}
        Ok(_) => return,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fs::create_dir_all(&cdir).is_err() || !is_real_dir(&cdir) {
                return;
            }
        }
        Err(_) => return,
    }
    let path = cache_path(root, k);
    match fs::symlink_metadata(&path) {
        Ok(m) if !m.file_type().is_symlink() && m.is_file() => {}
        Ok(_) => return, // Never write through a symlink or over a directory.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return,
    }
    if items.is_empty() {
        let _ = fs::remove_file(&path);
        return;
    }
    let Ok(at) = snapshot_at.duration_since(SystemTime::UNIX_EPOCH) else {
        return;
    };
    let Some(bytes) = encode_file(stamp_text, at.as_secs(), at.subsec_nanos(), items) else {
        return;
    };
    if bytes.len() as u64 > MAX_CACHE_FILE {
        return;
    }
    let _ = write_atomic(&path, &bytes);
}

fn encode_file(
    stamp_text: &str,
    written_secs: u64,
    written_nanos: u32,
    items: &[(Entry, Record)],
) -> Option<Vec<u8>> {
    let mut payloads = Vec::new();
    let mut kept: Vec<(usize, u32, u32, u64, u32)> = Vec::with_capacity(items.len());
    let mut sup_indices: Vec<usize> = Vec::new();

    for (idx, (e, rec)) in items.iter().enumerate() {
        if e.link || !e.is_file {
            continue;
        }
        let Some(m) = e
            .modified
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        else {
            continue;
        };
        let start = u32::try_from(payloads.len()).ok()?;
        encode_rec(&mut payloads, rec)?;
        let end = u32::try_from(payloads.len()).ok()?;
        kept.push((idx, start, end - start, m.as_secs(), m.subsec_nanos()));
        if !rec.meta.supersedes.is_empty() {
            sup_indices.push(idx);
        }
    }

    let mut out = Vec::with_capacity(payloads.len() + kept.len() * 64 + 128);
    out.extend_from_slice(MAGIC);
    write_u32(&mut out, FORMAT_VERSION);
    write_str(&mut out, crate::VERSION)?;
    write_str(&mut out, stamp_text)?;
    write_u64(&mut out, written_secs);
    write_u32(&mut out, written_nanos);
    write_u32(&mut out, u32::try_from(kept.len()).ok()?);

    for &(idx, poff, plen, m_secs, m_nanos) in &kept {
        let e = &items[idx].0;
        write_str(&mut out, &e.name)?;
        write_u64(&mut out, e.len);
        write_u64(&mut out, m_secs);
        write_u32(&mut out, m_nanos);
        write_u64(&mut out, e.ino);
        write_i64(&mut out, e.changed.0);
        write_i64(&mut out, e.changed.1);
        write_u32(&mut out, poff);
        write_u32(&mut out, plen);
    }

    write_u32(&mut out, u32::try_from(sup_indices.len()).ok()?);
    for idx in sup_indices {
        let m = &items[idx].1.meta;
        write_str(&mut out, &m.id)?;
        write_str(&mut out, &m.created)?;
        write_str_vec(&mut out, &m.supersedes)?;
    }

    write_u32(&mut out, u32::try_from(payloads.len()).ok()?);
    out.extend_from_slice(&payloads);
    let sum = fnv1a(&out);
    write_u64(&mut out, sum);
    Some(out)
}

fn kind_to_u8(k: Kind) -> u8 {
    match k {
        Kind::Intent => 0,
        Kind::Decision => 1,
        Kind::Contract => 2,
        Kind::Assumption => 3,
        Kind::Question => 4,
        Kind::Lesson => 5,
        Kind::Control => 6,
        Kind::Unknown => 7,
    }
}

fn u8_to_kind(b: u8) -> Option<Kind> {
    match b {
        0 => Some(Kind::Intent),
        1 => Some(Kind::Decision),
        2 => Some(Kind::Contract),
        3 => Some(Kind::Assumption),
        4 => Some(Kind::Question),
        5 => Some(Kind::Lesson),
        6 => Some(Kind::Control),
        7 => Some(Kind::Unknown),
        _ => None,
    }
}

fn encode_rec(out: &mut Vec<u8>, r: &Record) -> Option<()> {
    let m = &r.meta;
    write_str(out, &m.id)?;
    out.push(kind_to_u8(m.kind));
    write_str(out, &m.title)?;
    write_str(out, &m.created)?;
    write_str_vec(out, &m.links)?;
    write_str_vec(out, &m.supersedes)?;
    write_str_vec(out, &m.paths)?;
    write_str_vec(out, &m.tags)?;
    write_str(out, &m.subject)?;
    write_str(out, &m.source)?;
    write_str(out, &m.tracker)?;
    write_str(out, &m.check)?;
    write_str(out, &m.severity)?;
    match m.confidence {
        Some(c) => {
            out.push(1);
            write_u64(out, c.to_bits());
        }
        None => out.push(0),
    }
    match m.leash {
        Some(l) => {
            out.push(1);
            write_u32(out, l);
        }
        None => out.push(0),
    }
    write_str(out, &r.body)?;
    write_str(out, &r.path)?;
    write_str_vec(out, &r.newer)?;
    Some(())
}

fn decode_rec(r: &mut Reader<'_>) -> Option<Record> {
    let id = r.read_string()?;
    let kind = u8_to_kind(r.read_u8()?)?;
    let title = r.read_string()?;
    let created = r.read_string()?;
    let links = r.read_str_vec()?;
    let supersedes = r.read_str_vec()?;
    let paths = r.read_str_vec()?;
    let tags = r.read_str_vec()?;
    let subject = r.read_string()?;
    let source = r.read_string()?;
    let tracker = r.read_string()?;
    let check = r.read_string()?;
    let severity = r.read_string()?;
    let confidence = match r.read_u8()? {
        0 => None,
        1 => Some(f64::from_bits(r.read_u64()?)),
        _ => return None,
    };
    let leash = match r.read_u8()? {
        0 => None,
        1 => Some(r.read_u32()?),
        _ => return None,
    };
    let body = r.read_string()?;
    let path = r.read_string()?;
    let newer = r.read_str_vec()?;
    Some(Record {
        meta: Meta {
            id,
            kind,
            title,
            created,
            links,
            supersedes,
            paths,
            tags,
            subject,
            source,
            tracker,
            check,
            severity,
            confidence,
            leash,
        },
        body,
        path,
        newer,
    })
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_str(out: &mut Vec<u8>, s: &str) -> Option<()> {
    write_u32(out, u32::try_from(s.len()).ok()?);
    out.extend_from_slice(s.as_bytes());
    Some(())
}

fn write_str_vec(out: &mut Vec<u8>, v: &[String]) -> Option<()> {
    write_u32(out, u32::try_from(v.len()).ok()?);
    for s in v {
        write_str(out, s)?;
    }
    Some(())
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn eof(&self) -> bool {
        self.pos == self.buf.len()
    }

    fn take_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.take_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take_bytes(4)?.try_into().ok()?))
    }

    fn read_u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take_bytes(8)?.try_into().ok()?))
    }

    fn read_i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take_bytes(8)?.try_into().ok()?))
    }

    fn read_str(&mut self) -> Option<&'a str> {
        let len = self.read_u32()? as usize;
        std::str::from_utf8(self.take_bytes(len)?).ok()
    }

    fn read_string(&mut self) -> Option<String> {
        self.read_str().map(str::to_string)
    }

    fn read_str_vec(&mut self) -> Option<Vec<String>> {
        let n = self.read_u32()? as usize;
        // Each string needs at least its 4-byte length prefix.
        if n > (self.buf.len() - self.pos) / 4 {
            return None;
        }
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            v.push(self.read_string()?);
        }
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish_with_checksum(mut body: Vec<u8>) -> Vec<u8> {
        let c = fnv1a(&body);
        body.extend_from_slice(&c.to_le_bytes());
        body
    }

    #[test]
    fn decode_rejects_out_of_range_nanos_without_panicking() {
        // written_nanos >= 1_000_000_000
        let mut bad_written = Vec::new();
        bad_written.extend_from_slice(MAGIC);
        write_u32(&mut bad_written, FORMAT_VERSION);
        write_str(&mut bad_written, crate::VERSION).unwrap();
        write_str(&mut bad_written, "stamp").unwrap();
        write_u64(&mut bad_written, 100);
        write_u32(&mut bad_written, 1_000_000_000);
        write_u32(&mut bad_written, 0);
        write_u32(&mut bad_written, 0);
        write_u32(&mut bad_written, 0);
        assert!(decode_file(&finish_with_checksum(bad_written), "stamp").is_none());

        // m_secs == u64::MAX with m_nanos >= 1_000_000_000 would panic in Duration::new
        let mut bad_entry = Vec::new();
        bad_entry.extend_from_slice(MAGIC);
        write_u32(&mut bad_entry, FORMAT_VERSION);
        write_str(&mut bad_entry, crate::VERSION).unwrap();
        write_str(&mut bad_entry, "stamp").unwrap();
        write_u64(&mut bad_entry, 100);
        write_u32(&mut bad_entry, 0);
        write_u32(&mut bad_entry, 1);
        write_str(&mut bad_entry, "dec-aaaaaa").unwrap();
        write_u64(&mut bad_entry, 10);
        write_u64(&mut bad_entry, u64::MAX);
        write_u32(&mut bad_entry, 1_000_000_000);
        write_u64(&mut bad_entry, 1);
        write_i64(&mut bad_entry, 0);
        write_i64(&mut bad_entry, 0);
        write_u32(&mut bad_entry, 0);
        write_u32(&mut bad_entry, 0);
        write_u32(&mut bad_entry, 0);
        write_u32(&mut bad_entry, 0);
        assert!(decode_file(&finish_with_checksum(bad_entry), "stamp").is_none());
    }
}
