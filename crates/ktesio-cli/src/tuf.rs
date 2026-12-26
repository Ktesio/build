//! Signed Sigstore TUF client for refreshing cached trusted roots.
//!
//! Implements TUF specification §5.3–5.7 (`root` multi-hop rotation ->
//! `timestamp` -> `snapshot` -> `targets` -> `trusted_root.json`) with zero
//! extra crate dependencies:
//!
//! - OLPC canonical JSON serialization (sorting keys explicitly because
//!   workspace `serde_json` enables `preserve_order`).
//! - Threshold signature verification over P-256, P-384, and Ed25519 keys
//!   with deduplicated `keyid`s and `threshold >= 1`.
//! - Monotonic version checks against cached metadata (rollback protection),
//!   expiry checks against current UTC time, exact target length and SHA-256
//!   verification, and `provenance::parse_trusted_roots` validation before
//!   atomically updating `<cache_dir>/tuf/`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_compact as ed25519;
use ktesio_model::{Error, Result};
use p256::ecdsa::signature::Verifier as _;
use p256::pkcs8::DecodePublicKey as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::provenance::{self, b64_decode, hex, parse_rfc3339_utc};
use crate::update::sha256;

/// Official Sigstore Public Good TUF metadata CDN.
pub const DEFAULT_TUF_REPO: &str = "https://tuf-repo-cdn.sigstore.dev";
/// Embedded Sigstore Public Good TUF root (v16, valid through 2027-04-22).
pub const EMBEDDED_TUF_ROOT: &str = include_str!("sigstore_tuf_root.json");
/// Target file fetched from TUF for Sigstore keyless provenance verification.
pub const TRUSTED_ROOT_TARGET: &str = "trusted_root.json";
/// Hard cap on consecutive root rotations in one refresh (TUF §5.3.2).
const MAX_ROOT_HOPS: u64 = 64;
/// Fixed SPKI DER header for Ed25519 (RFC 8410).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Result of a verified TUF trusted-root refresh.
#[derive(Debug, Clone, Serialize)]
pub struct RefreshOut {
    pub repo: String,
    pub root_version: u64,
    pub timestamp_version: u64,
    pub snapshot_version: u64,
    pub targets_version: u64,
    pub target_sha256: String,
    pub path: String,
}

/// TUF metadata cache directory (`<cache_dir>/tuf`).
pub fn cache_dir() -> Option<PathBuf> {
    crate::update::cache_dir().map(|d| d.join("tuf"))
}

/// Path to the verified cached `trusted_root.json`, if a cache dir exists.
pub fn cached_trusted_root_path() -> Option<PathBuf> {
    cache_dir().map(|d| d.join(TRUSTED_ROOT_TARGET))
}

/// Current UTC Unix timestamp, or `KTESIO_TUF_NOW` when set for deterministic tests.
pub fn now_unix() -> i64 {
    if let Ok(v) = std::env::var("KTESIO_TUF_NOW")
        && let Ok(t) = v.trim().parse::<i64>()
    {
        return t;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn tuf_repo_url() -> String {
    std::env::var("KTESIO_TUF_REPO")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_TUF_REPO.into())
        .trim_end_matches('/')
        .to_string()
}

fn bootstrap_root_bytes() -> Result<Vec<u8>> {
    if let Ok(path) = std::env::var("KTESIO_TUF_ROOT")
        && !path.trim().is_empty()
    {
        return fs::read(&path)
            .map_err(|e| Error::env(format!("could not read TUF bootstrap root {path}: {e}")));
    }
    Ok(EMBEDDED_TUF_ROOT.as_bytes().to_vec())
}

/// Refresh Sigstore trusted roots via TUF using process environment and cache dir.
pub fn refresh() -> Result<RefreshOut> {
    let dir = cache_dir()
        .ok_or_else(|| Error::env("cannot locate cache directory for TUF trusted roots"))?;
    let repo = tuf_repo_url();
    let bootstrap = bootstrap_root_bytes()?;
    refresh_at(&repo, &dir, &bootstrap, now_unix())
}

/// Execute the full verified TUF refresh workflow into `dir` at UTC timestamp `now`.
pub fn refresh_at(repo: &str, dir: &Path, bootstrap_root: &[u8], now: i64) -> Result<RefreshOut> {
    let repo = repo.trim_end_matches('/');
    reject_symlink_path(dir)?;

    let bootstrap_doc = parse_signed_doc(bootstrap_root, "bootstrap root")?;
    let bootstrap_meta = parse_root(&bootstrap_doc.signed)?;
    verify_role_signatures(
        &bootstrap_doc,
        &bootstrap_meta.keys,
        &bootstrap_meta.roles,
        "root",
    )?;

    // Start from cached root if present and at least as new as bootstrap; otherwise bootstrap.
    let (mut root_bytes, mut root_meta) = load_initial_root(dir, bootstrap_root, bootstrap_meta)?;
    let initial_root = root_meta.clone();

    // TUF §5.3: walk N+1.root.json until 404/NotFound.
    let mut rotated = false;
    for _ in 0..MAX_ROOT_HOPS {
        let next_ver = root_meta.version.saturating_add(1);
        let url = format!("{repo}/{next_ver}.root.json");
        let Some(next_bytes) = fetch_optional(&url)? else {
            break;
        };
        let next_doc = parse_signed_doc(&next_bytes, &format!("{next_ver}.root.json"))?;
        let next_meta = parse_root(&next_doc.signed)?;
        if next_meta.version != next_ver {
            return Err(Error::env(format!(
                "TUF root version mismatch: {next_ver}.root.json claims version {}",
                next_meta.version
            )));
        }
        // Must satisfy BOTH previous root N and new root N+1 thresholds.
        verify_role_signatures(&next_doc, &root_meta.keys, &root_meta.roles, "root")?;
        verify_role_signatures(&next_doc, &next_meta.keys, &next_meta.roles, "root")?;
        root_bytes = next_bytes;
        root_meta = next_meta;
        rotated = true;
    }

    // TUF §5.3.10: final root must not be expired.
    if root_meta.expires <= now {
        return Err(Error::env(format!(
            "TUF root v{} is expired ({})",
            root_meta.version, root_meta.expires_raw
        )));
    }

    // TUF §5.3.11: if root rotation changed timestamp or snapshot keys, cached
    // timestamp/snapshot metadata from the old keys cannot enforce rollback.
    let keys_rotated = rotated
        && (!same_role_keys(&initial_root, &root_meta, "timestamp")
            || !same_role_keys(&initial_root, &root_meta, "snapshot"));

    let cached_ts = if keys_rotated {
        None
    } else {
        load_cached_timestamp(dir)
    };
    let cached_snap = if keys_rotated {
        None
    } else {
        load_cached_snapshot(dir)
    };
    let cached_targ = if keys_rotated {
        None
    } else {
        load_cached_targets(dir)
    };

    // TUF §5.4: fetch and verify timestamp.json.
    let ts_bytes = fetch_required(&format!("{repo}/timestamp.json"))?;
    let ts_doc = parse_signed_doc(&ts_bytes, "timestamp.json")?;
    verify_role_signatures(&ts_doc, &root_meta.keys, &root_meta.roles, "timestamp")?;
    let ts_meta = parse_timestamp(&ts_doc.signed)?;
    if let Some(prev) = &cached_ts {
        if ts_meta.version < prev.version {
            return Err(Error::env(format!(
                "TUF rollback detected: timestamp version {} < cached {}",
                ts_meta.version, prev.version
            )));
        }
        if ts_meta.snapshot.version < prev.snapshot.version {
            return Err(Error::env(format!(
                "TUF rollback detected: timestamp snapshot version {} < cached {}",
                ts_meta.snapshot.version, prev.snapshot.version
            )));
        }
    }
    if ts_meta.expires <= now {
        return Err(Error::env(format!(
            "TUF timestamp v{} is expired ({})",
            ts_meta.version, ts_meta.expires_raw
        )));
    }

    // TUF §5.5: fetch and verify snapshot.json.
    let snap_ver = ts_meta.snapshot.version;
    let snap_url = if root_meta.consistent_snapshot {
        format!("{repo}/{snap_ver}.snapshot.json")
    } else {
        format!("{repo}/snapshot.json")
    };
    let snap_bytes = fetch_required(&snap_url)?;
    verify_meta_file(&snap_bytes, &ts_meta.snapshot, "snapshot.json")?;
    let snap_doc = parse_signed_doc(&snap_bytes, "snapshot.json")?;
    verify_role_signatures(&snap_doc, &root_meta.keys, &root_meta.roles, "snapshot")?;
    let snap_meta = parse_snapshot(&snap_doc.signed)?;
    if snap_meta.version != snap_ver {
        return Err(Error::env(format!(
            "TUF snapshot version {} does not match timestamp meta version {snap_ver}",
            snap_meta.version
        )));
    }
    if let Some(prev) = &cached_snap {
        if snap_meta.version < prev.version {
            return Err(Error::env(format!(
                "TUF rollback detected: snapshot version {} < cached {}",
                snap_meta.version, prev.version
            )));
        }
        if snap_meta.targets.version < prev.targets.version {
            return Err(Error::env(format!(
                "TUF rollback detected: snapshot targets version {} < cached {}",
                snap_meta.targets.version, prev.targets.version
            )));
        }
    }
    if snap_meta.expires <= now {
        return Err(Error::env(format!(
            "TUF snapshot v{} is expired ({})",
            snap_meta.version, snap_meta.expires_raw
        )));
    }

    // TUF §5.6: fetch and verify targets.json.
    let targ_ver = snap_meta.targets.version;
    let targ_url = if root_meta.consistent_snapshot {
        format!("{repo}/{targ_ver}.targets.json")
    } else {
        format!("{repo}/targets.json")
    };
    let targ_bytes = fetch_required(&targ_url)?;
    verify_meta_file(&targ_bytes, &snap_meta.targets, "targets.json")?;
    let targ_doc = parse_signed_doc(&targ_bytes, "targets.json")?;
    verify_role_signatures(&targ_doc, &root_meta.keys, &root_meta.roles, "targets")?;
    let targ_meta = parse_targets(&targ_doc.signed)?;
    if targ_meta.version != targ_ver {
        return Err(Error::env(format!(
            "TUF targets version {} does not match snapshot meta version {targ_ver}",
            targ_meta.version
        )));
    }
    if let Some(prev) = &cached_targ
        && targ_meta.version < prev.version
    {
        return Err(Error::env(format!(
            "TUF rollback detected: targets version {} < cached {}",
            targ_meta.version, prev.version
        )));
    }
    if targ_meta.expires <= now {
        return Err(Error::env(format!(
            "TUF targets v{} is expired ({})",
            targ_meta.version, targ_meta.expires_raw
        )));
    }

    // TUF §5.7: fetch and verify trusted_root.json target.
    let target = targ_meta.trusted_root.ok_or_else(|| {
        Error::env(format!(
            "TUF targets metadata does not list {TRUSTED_ROOT_TARGET}"
        ))
    })?;
    let target_url = if root_meta.consistent_snapshot {
        format!("{repo}/targets/{}.{TRUSTED_ROOT_TARGET}", target.sha256)
    } else {
        format!("{repo}/targets/{TRUSTED_ROOT_TARGET}")
    };
    let target_bytes = fetch_required(&target_url)?;
    if target_bytes.len() as u64 != target.length {
        return Err(Error::env(format!(
            "TUF target {TRUSTED_ROOT_TARGET} length mismatch: expected {}, got {}",
            target.length,
            target_bytes.len()
        )));
    }
    let got_sha256 = hex(&sha256(&target_bytes));
    if !got_sha256.eq_ignore_ascii_case(&target.sha256) {
        return Err(Error::env(format!(
            "TUF target {TRUSTED_ROOT_TARGET} SHA-256 mismatch: expected {}, got {got_sha256}",
            target.sha256
        )));
    }
    let target_text = std::str::from_utf8(&target_bytes)
        .map_err(|_| Error::env("TUF trusted_root.json is not valid UTF-8"))?;
    // Validate the Sigstore TrustedRoot structure before committing anything to disk.
    provenance::parse_trusted_roots(target_text)?;

    // Atomic commit to cache dir (only reached when the entire chain verified).
    fs::create_dir_all(dir)?;
    reject_symlink_path(dir)?;
    write_atomic(&dir.join("root.json"), &root_bytes)?;
    write_atomic(&dir.join("timestamp.json"), &ts_bytes)?;
    write_atomic(&dir.join("snapshot.json"), &snap_bytes)?;
    write_atomic(&dir.join("targets.json"), &targ_bytes)?;
    let target_path = dir.join(TRUSTED_ROOT_TARGET);
    write_atomic(&target_path, &target_bytes)?;

    Ok(RefreshOut {
        repo: repo.to_string(),
        root_version: root_meta.version,
        timestamp_version: ts_meta.version,
        snapshot_version: snap_meta.version,
        targets_version: targ_meta.version,
        target_sha256: got_sha256,
        path: target_path.display().to_string(),
    })
}

fn load_initial_root(
    dir: &Path,
    bootstrap_bytes: &[u8],
    bootstrap_meta: RootMeta,
) -> Result<(Vec<u8>, RootMeta)> {
    let cached_path = dir.join("root.json");
    if let Ok(m) = fs::symlink_metadata(&cached_path)
        && m.is_file()
        && let Ok(bytes) = fs::read(&cached_path)
        && let Ok(doc) = parse_signed_doc(&bytes, "cached root.json")
        && let Ok(meta) = parse_root(&doc.signed)
        && meta.version >= bootstrap_meta.version
        && verify_role_signatures(&doc, &meta.keys, &meta.roles, "root").is_ok()
    {
        return Ok((bytes, meta));
    }
    Ok((bootstrap_bytes.to_vec(), bootstrap_meta))
}

fn load_cached_timestamp(dir: &Path) -> Option<TimestampMeta> {
    let p = dir.join("timestamp.json");
    if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let bytes = fs::read(&p).ok()?;
    let doc = parse_signed_doc(&bytes, "cached timestamp.json").ok()?;
    parse_timestamp(&doc.signed).ok()
}

fn load_cached_snapshot(dir: &Path) -> Option<SnapshotMeta> {
    let p = dir.join("snapshot.json");
    if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let bytes = fs::read(&p).ok()?;
    let doc = parse_signed_doc(&bytes, "cached snapshot.json").ok()?;
    parse_snapshot(&doc.signed).ok()
}

fn load_cached_targets(dir: &Path) -> Option<TargetsMeta> {
    let p = dir.join("targets.json");
    if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let bytes = fs::read(&p).ok()?;
    let doc = parse_signed_doc(&bytes, "cached targets.json").ok()?;
    parse_targets(&doc.signed).ok()
}

fn same_role_keys(a: &RootMeta, b: &RootMeta, role: &str) -> bool {
    let (Some(ra), Some(rb)) = (a.roles.get(role), b.roles.get(role)) else {
        return false;
    };
    if ra.threshold != rb.threshold || ra.keyids != rb.keyids {
        return false;
    }
    ra.keyids.iter().all(|id| a.keys.get(id) == b.keys.get(id))
}

fn reject_symlink_path(path: &Path) -> Result<()> {
    if let Ok(m) = fs::symlink_metadata(path)
        && m.file_type().is_symlink()
    {
        return Err(Error::env(format!(
            "refusing to use symlinked TUF path {}",
            path.display()
        )));
    }
    Ok(())
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<()> {
    reject_symlink_path(dest)?;
    let tmp = dest.with_extension(format!("tmp.{}", std::process::id()));
    reject_symlink_path(&tmp)?;
    fs::write(&tmp, bytes)?;
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    #[cfg(windows)]
    {
        // `file:///C:/...` -> `C:/...`
        let trimmed = rest.strip_prefix('/').unwrap_or(rest);
        Some(PathBuf::from(trimmed))
    }
    #[cfg(not(windows))]
    {
        Some(PathBuf::from(rest))
    }
}

fn fetch_optional(url: &str) -> Result<Option<Vec<u8>>> {
    if let Some(path) = file_url_path(url) {
        return match fs::read(&path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::env(format!("read {}: {e}", path.display()))),
        };
    }
    let out = Command::new("curl")
        .args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            "20M",
            "-sSL",
            "--retry",
            "2",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--retry-max-time",
            "30",
            "-w",
            "\n%{http_code}",
        ])
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| Error::env(format!("curl not available: {e}")))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(Error::env(format!("fetch {url}: {}", msg.trim())));
    }
    let body = out.stdout;
    let Some(nl) = body.iter().rposition(|&b| b == b'\n') else {
        return Err(Error::env(format!("fetch {url}: malformed HTTP response")));
    };
    let code = std::str::from_utf8(&body[nl + 1..]).unwrap_or("").trim();
    match code {
        "200" => Ok(Some(body[..nl].to_vec())),
        "404" => Ok(None),
        other => Err(Error::env(format!("fetch {url}: HTTP {other}"))),
    }
}

fn fetch_required(url: &str) -> Result<Vec<u8>> {
    fetch_optional(url)?.ok_or_else(|| Error::env(format!("TUF metadata not found at {url}")))
}

#[derive(Debug)]
struct SignedDoc {
    signatures: Vec<RawSig>,
    signed: Value,
}

#[derive(Debug, Deserialize)]
struct RawSig {
    keyid: String,
    sig: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TufKey {
    keytype: String,
    scheme: String,
    public: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RoleSpec {
    keyids: Vec<String>,
    threshold: usize,
}

#[derive(Debug, Clone)]
struct RootMeta {
    version: u64,
    expires: i64,
    expires_raw: String,
    consistent_snapshot: bool,
    keys: BTreeMap<String, TufKey>,
    roles: BTreeMap<String, RoleSpec>,
}

#[derive(Debug, Clone)]
struct MetaFileRef {
    version: u64,
    length: Option<u64>,
    sha256: Option<String>,
}

#[derive(Debug, Clone)]
struct TimestampMeta {
    version: u64,
    expires: i64,
    expires_raw: String,
    snapshot: MetaFileRef,
}

#[derive(Debug, Clone)]
struct SnapshotMeta {
    version: u64,
    expires: i64,
    expires_raw: String,
    targets: MetaFileRef,
}

#[derive(Debug, Clone)]
struct TargetFileRef {
    length: u64,
    sha256: String,
}

#[derive(Debug, Clone)]
struct TargetsMeta {
    version: u64,
    expires: i64,
    expires_raw: String,
    trusted_root: Option<TargetFileRef>,
}

fn parse_signed_doc(bytes: &[u8], label: &str) -> Result<SignedDoc> {
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::env(format!("malformed TUF {label}: {e}")))?;
    let sigs_val = v
        .get("signatures")
        .ok_or_else(|| Error::env(format!("TUF {label} missing signatures")))?;
    let signatures: Vec<RawSig> = serde_json::from_value(sigs_val.clone())
        .map_err(|e| Error::env(format!("malformed TUF {label} signatures: {e}")))?;
    let signed = v
        .get("signed")
        .filter(|s| s.is_object())
        .cloned()
        .ok_or_else(|| Error::env(format!("TUF {label} missing signed object")))?;
    Ok(SignedDoc { signatures, signed })
}

fn check_common_signed(signed: &Value, expected_type: &str) -> Result<(u64, i64, String)> {
    let ty = signed.get("_type").and_then(Value::as_str).unwrap_or("");
    if ty != expected_type {
        return Err(Error::env(format!(
            "unexpected TUF metadata type {ty:?}, expected {expected_type:?}"
        )));
    }
    let spec = signed
        .get("spec_version")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !spec.starts_with("1.") {
        return Err(Error::env(format!("unsupported TUF spec_version {spec:?}")));
    }
    let version = signed
        .get("version")
        .and_then(Value::as_u64)
        .filter(|&v| v >= 1)
        .ok_or_else(|| Error::env(format!("TUF {expected_type} missing positive version")))?;
    let expires_raw = signed
        .get("expires")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::env(format!("TUF {expected_type} missing expires")))?
        .to_string();
    let expires = parse_rfc3339_utc(&expires_raw)?;
    Ok((version, expires, expires_raw))
}

fn parse_root(signed: &Value) -> Result<RootMeta> {
    let (version, expires, expires_raw) = check_common_signed(signed, "root")?;
    let consistent_snapshot = signed
        .get("consistent_snapshot")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let keys_obj = signed
        .get("keys")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::env("TUF root missing keys map"))?;
    let mut keys = BTreeMap::new();
    for (id, kv) in keys_obj {
        let keytype = kv
            .get("keytype")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::env(format!("TUF key {id} missing keytype")))?
            .to_string();
        let scheme = kv
            .get("scheme")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::env(format!("TUF key {id} missing scheme")))?
            .to_string();
        let public = kv
            .pointer("/keyval/public")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::env(format!("TUF key {id} missing keyval.public")))?
            .to_string();
        keys.insert(
            id.clone(),
            TufKey {
                keytype,
                scheme,
                public,
            },
        );
    }
    let roles_obj = signed
        .get("roles")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::env("TUF root missing roles map"))?;
    let mut roles = BTreeMap::new();
    for (role, rv) in roles_obj {
        let threshold = rv
            .get("threshold")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::env(format!("TUF role {role} missing threshold")))?
            as usize;
        if threshold == 0 {
            return Err(Error::env(format!(
                "TUF role {role} has invalid threshold 0"
            )));
        }
        let keyids = rv
            .get("keyids")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::env(format!("TUF role {role} missing keyids")))?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Error::env(format!("TUF role {role} has non-string keyid")))
            })
            .collect::<Result<Vec<_>>>()?;
        roles.insert(role.clone(), RoleSpec { keyids, threshold });
    }
    for req in ["root", "timestamp", "snapshot", "targets"] {
        if !roles.contains_key(req) {
            return Err(Error::env(format!(
                "TUF root missing required role {req:?}"
            )));
        }
    }
    Ok(RootMeta {
        version,
        expires,
        expires_raw,
        consistent_snapshot,
        keys,
        roles,
    })
}

fn parse_meta_ref(v: &Value, label: &str) -> Result<MetaFileRef> {
    let version = v
        .get("version")
        .and_then(Value::as_u64)
        .filter(|&ver| ver >= 1)
        .ok_or_else(|| {
            Error::env(format!(
                "TUF meta entry for {label} missing positive version"
            ))
        })?;
    let length = v.get("length").and_then(Value::as_u64);
    let sha256 = v
        .pointer("/hashes/sha256")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(MetaFileRef {
        version,
        length,
        sha256,
    })
}

fn parse_timestamp(signed: &Value) -> Result<TimestampMeta> {
    let (version, expires, expires_raw) = check_common_signed(signed, "timestamp")?;
    let snap = signed
        .pointer("/meta/snapshot.json")
        .ok_or_else(|| Error::env("TUF timestamp missing meta[\"snapshot.json\"]"))?;
    let snapshot = parse_meta_ref(snap, "snapshot.json")?;
    Ok(TimestampMeta {
        version,
        expires,
        expires_raw,
        snapshot,
    })
}

fn parse_snapshot(signed: &Value) -> Result<SnapshotMeta> {
    let (version, expires, expires_raw) = check_common_signed(signed, "snapshot")?;
    let targ = signed
        .pointer("/meta/targets.json")
        .ok_or_else(|| Error::env("TUF snapshot missing meta[\"targets.json\"]"))?;
    let targets = parse_meta_ref(targ, "targets.json")?;
    Ok(SnapshotMeta {
        version,
        expires,
        expires_raw,
        targets,
    })
}

fn parse_targets(signed: &Value) -> Result<TargetsMeta> {
    let (version, expires, expires_raw) = check_common_signed(signed, "targets")?;
    let targets = signed
        .get("targets")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::env("TUF targets missing targets map"))?;
    let trusted_root = if let Some(tv) = targets.get(TRUSTED_ROOT_TARGET) {
        let length = tv
            .get("length")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::env("TUF trusted_root.json missing length"))?;
        let sha256 = tv
            .pointer("/hashes/sha256")
            .and_then(Value::as_str)
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| Error::env("TUF trusted_root.json missing valid sha256 hash"))?
            .to_ascii_lowercase();
        Some(TargetFileRef { length, sha256 })
    } else {
        None
    };
    Ok(TargetsMeta {
        version,
        expires,
        expires_raw,
        trusted_root,
    })
}

fn verify_meta_file(bytes: &[u8], expected: &MetaFileRef, label: &str) -> Result<()> {
    if let Some(len) = expected.length
        && bytes.len() as u64 != len
    {
        return Err(Error::env(format!(
            "TUF {label} length mismatch: expected {len}, got {}",
            bytes.len()
        )));
    }
    if let Some(want) = &expected.sha256 {
        let got = hex(&sha256(bytes));
        if !got.eq_ignore_ascii_case(want) {
            return Err(Error::env(format!(
                "TUF {label} SHA-256 mismatch: expected {want}, got {got}"
            )));
        }
    }
    Ok(())
}

fn verify_role_signatures(
    doc: &SignedDoc,
    keys: &BTreeMap<String, TufKey>,
    roles: &BTreeMap<String, RoleSpec>,
    role_name: &str,
) -> Result<()> {
    let role = roles
        .get(role_name)
        .ok_or_else(|| Error::env(format!("TUF root missing role {role_name:?}")))?;
    if role.threshold == 0 {
        return Err(Error::env(format!("TUF role {role_name:?} threshold is 0")));
    }
    let payload = canonical_json(&doc.signed)?;
    let authorized: HashSet<&str> = role.keyids.iter().map(String::as_str).collect();
    let mut verified_keyids: HashSet<&str> = HashSet::new();
    for sig in &doc.signatures {
        if !authorized.contains(sig.keyid.as_str()) {
            continue;
        }
        if verified_keyids.contains(sig.keyid.as_str()) {
            continue;
        }
        let Some(key) = keys.get(&sig.keyid) else {
            continue;
        };
        let Ok(sig_bytes) = decode_hex(&sig.sig) else {
            continue;
        };
        if verify_tuf_sig(key, &payload, &sig_bytes).is_ok() {
            verified_keyids.insert(sig.keyid.as_str());
        }
    }
    if verified_keyids.len() < role.threshold {
        return Err(Error::env(format!(
            "TUF {role_name} threshold signature check failed: verified {} of {} required",
            verified_keyids.len(),
            role.threshold
        )));
    }
    Ok(())
}

fn verify_tuf_sig(key: &TufKey, msg: &[u8], sig: &[u8]) -> Result<()> {
    match key.scheme.as_str() {
        "ecdsa-sha2-nistp256" => {
            let der = decode_pem_spki(&key.public)?;
            let vk = p256::ecdsa::VerifyingKey::from_public_key_der(&der)
                .map_err(|e| Error::env(format!("invalid P-256 TUF key: {e}")))?;
            let ds = p256::ecdsa::DerSignature::try_from(sig)
                .map_err(|e| Error::env(format!("malformed P-256 TUF signature: {e}")))?;
            vk.verify(msg, &ds)
                .map_err(|_| Error::env("P-256 TUF signature verification failed"))
        }
        "ecdsa-sha2-nistp384" => {
            let der = decode_pem_spki(&key.public)?;
            let vk = p384::ecdsa::VerifyingKey::from_public_key_der(&der)
                .map_err(|e| Error::env(format!("invalid P-384 TUF key: {e}")))?;
            let ds = p384::ecdsa::DerSignature::try_from(sig)
                .map_err(|e| Error::env(format!("malformed P-384 TUF signature: {e}")))?;
            vk.verify(msg, &ds)
                .map_err(|_| Error::env("P-384 TUF signature verification failed"))
        }
        "ed25519" => {
            let pk = decode_ed25519_public(&key.public)?;
            let es = ed25519::Signature::from_slice(sig)
                .map_err(|e| Error::env(format!("malformed Ed25519 TUF signature: {e}")))?;
            pk.verify(msg, &es)
                .map_err(|_| Error::env("Ed25519 TUF signature verification failed"))
        }
        other => Err(Error::env(format!("unsupported TUF key scheme {other:?}"))),
    }
}

fn decode_pem_spki(public: &str) -> Result<Vec<u8>> {
    let mut b64 = String::new();
    let mut in_body = false;
    for line in public.lines() {
        let l = line.trim();
        if l == "-----BEGIN PUBLIC KEY-----" {
            in_body = true;
            continue;
        }
        if l == "-----END PUBLIC KEY-----" {
            break;
        }
        if in_body {
            b64.push_str(l);
        }
    }
    if b64.is_empty() {
        return Err(Error::env("TUF public key missing PEM PUBLIC KEY block"));
    }
    b64_decode(&b64)
}

fn decode_ed25519_public(public: &str) -> Result<ed25519::PublicKey> {
    let trimmed = public.trim();
    if trimmed.contains("BEGIN PUBLIC KEY") {
        let der = decode_pem_spki(trimmed)?;
        if der.len() == 44 && der[..12] == ED25519_SPKI_PREFIX {
            return ed25519::PublicKey::from_slice(&der[12..])
                .map_err(|e| Error::env(format!("invalid Ed25519 SPKI key: {e}")));
        }
        return Err(Error::env("invalid Ed25519 SPKI DER encoding"));
    }
    let raw = decode_hex(trimmed)?;
    ed25519::PublicKey::from_slice(&raw)
        .map_err(|e| Error::env(format!("invalid Ed25519 hex public key: {e}")))
}

fn decode_hex(s: &str) -> Result<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return Err(Error::env("odd-length hex string"));
    }
    let mut out = Vec::with_capacity(b.len() / 2);
    for pair in b.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(Error::env("invalid hex character")),
    }
}

/// OLPC canonical JSON encoding (sorted object keys, no extraneous whitespace).
pub(crate) fn canonical_json(v: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    write_canonical(v, &mut out)?;
    Ok(out)
}

fn write_olpc_string(s: &str, out: &mut Vec<u8>) {
    // OLPC Canonical JSON (used by TUF / securesystemslib): escape ONLY `\` and `"`.
    // Control characters such as `\n` in PEM public keys are emitted verbatim.
    out.push(b'"');
    for &b in s.as_bytes() {
        if b == b'\\' || b == b'"' {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b'"');
}

fn write_canonical(v: &Value, out: &mut Vec<u8>) -> Result<()> {
    match v {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            if n.is_f64() && !n.is_i64() && !n.is_u64() {
                return Err(Error::env(
                    "TUF canonical JSON forbids floating-point numbers",
                ));
            }
            out.extend_from_slice(n.to_string().as_bytes());
        }
        Value::String(s) => write_olpc_string(s, out),
        Value::Array(arr) => {
            out.push(b'[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_canonical(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push(b'{');
            for (i, (k, val)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_olpc_string(k, out);
                out.push(b':');
                write_canonical(val, out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_compact::{KeyPair, Seed};
    use serde_json::json;

    fn kp(seed: u8) -> (String, KeyPair) {
        let pair = KeyPair::from_seed(Seed::new([seed; 32]));
        (hex(&sha256(pair.pk.as_ref())), pair)
    }

    fn sign(signed: Value, signers: &[&(String, KeyPair)]) -> Vec<u8> {
        let payload = canonical_json(&signed).unwrap();
        let sigs: Vec<Value> = signers
            .iter()
            .map(|(id, p)| json!({ "keyid": id, "sig": hex(p.sk.sign(&payload, None).as_ref()) }))
            .collect();
        serde_json::to_vec(&json!({ "signatures": sigs, "signed": signed })).unwrap()
    }

    fn ed_pem(pk: &ed25519::PublicKey) -> String {
        let mut spki = Vec::with_capacity(44);
        spki.extend_from_slice(&ED25519_SPKI_PREFIX);
        spki.extend_from_slice(pk.as_ref());
        const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in spki.chunks(3) {
            let n = ((c[0] as u32) << 16)
                | ((*c.get(1).unwrap_or(&0) as u32) << 8)
                | (*c.get(2).unwrap_or(&0) as u32);
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push(if c.len() > 1 {
                B64[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if c.len() > 2 {
                B64[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        format!("-----BEGIN PUBLIC KEY-----\n{out}\n-----END PUBLIC KEY-----\n")
    }

    #[test]
    fn embedded_sigstore_tuf_root_self_verifies() {
        let doc = parse_signed_doc(EMBEDDED_TUF_ROOT.as_bytes(), "embedded root").unwrap();
        let meta = parse_root(&doc.signed).unwrap();
        assert_eq!(meta.version, 16);
        assert!(meta.consistent_snapshot);
        assert_eq!(meta.roles["root"].threshold, 3);
        verify_role_signatures(&doc, &meta.keys, &meta.roles, "root").unwrap();
    }

    #[test]
    fn canonical_json_sorts_keys_recursively_and_rejects_floats() {
        let v: Value = serde_json::from_str(
            r#"{"z": 1, "a": {"d": true, "b": [2, {"y": "a\nb\"c\\d", "x": null}]}}"#,
        )
        .unwrap();
        let bytes = canonical_json(&v).unwrap();
        assert_eq!(
            std::str::from_utf8(&bytes).unwrap(),
            "{\"a\":{\"b\":[2,{\"x\":null,\"y\":\"a\nb\\\"c\\\\d\"}],\"d\":true},\"z\":1}"
        );
        let float_v: Value = serde_json::from_str(r#"{"x": 1.5}"#).unwrap();
        assert!(canonical_json(&float_v).is_err());
    }

    #[test]
    fn refresh_at_supports_non_consistent_snapshot_pem_ed25519_and_key_rotation() {
        struct Tmp(PathBuf);
        impl Drop for Tmp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let tmp = Tmp(std::env::temp_dir().join(format!("ktb-tuf-unit-{}", std::process::id())));
        let base = &tmp.0;
        let _ = fs::remove_dir_all(base);
        let repo = base.join("repo");
        let cache = base.join("cache");
        fs::create_dir_all(repo.join("targets")).unwrap();

        let r1 = kp(11);
        let ts1 = kp(12);
        let ts2 = kp(13);
        let sn1 = kp(14);
        let tg1 = kp(15);

        let root_val = |ver: u64, ts: &(String, KeyPair), use_pem: bool| {
            let pub_str = |k: &KeyPair| {
                if use_pem {
                    ed_pem(&k.pk)
                } else {
                    hex(k.pk.as_ref())
                }
            };
            json!({
                "_type": "root",
                "spec_version": "1.0.31",
                "consistent_snapshot": false,
                "version": ver,
                "expires": "2028-01-01T00:00:00Z",
                "keys": {
                    &r1.0: { "keytype": "ed25519", "scheme": "ed25519", "keyval": { "public": pub_str(&r1.1) } },
                    &ts.0: { "keytype": "ed25519", "scheme": "ed25519", "keyval": { "public": pub_str(&ts.1) } },
                    &sn1.0: { "keytype": "ed25519", "scheme": "ed25519", "keyval": { "public": pub_str(&sn1.1) } },
                    &tg1.0: { "keytype": "ed25519", "scheme": "ed25519", "keyval": { "public": pub_str(&tg1.1) } }
                },
                "roles": {
                    "root": { "keyids": [&r1.0], "threshold": 1 },
                    "timestamp": { "keyids": [&ts.0], "threshold": 1 },
                    "snapshot": { "keyids": [&sn1.0], "threshold": 1 },
                    "targets": { "keyids": [&tg1.0], "threshold": 1 }
                }
            })
        };

        let r1_bytes = sign(root_val(1, &ts1, true), &[&r1]);
        let tr = provenance::EMBEDDED_TRUSTED_ROOT.as_bytes();
        let tr_sha = hex(&sha256(tr));
        fs::write(repo.join("targets/trusted_root.json"), tr).unwrap();
        let targ = sign(
            json!({
                "_type": "targets", "spec_version": "1.0.31", "version": 5,
                "expires": "2028-01-01T00:00:00Z",
                "targets": { "trusted_root.json": { "length": tr.len(), "hashes": { "sha256": tr_sha } } }
            }),
            &[&tg1],
        );
        fs::write(repo.join("targets.json"), &targ).unwrap();
        let snap = sign(
            json!({
                "_type": "snapshot", "spec_version": "1.0.31", "version": 5,
                "expires": "2028-01-01T00:00:00Z",
                "meta": { "targets.json": { "version": 5 } }
            }),
            &[&sn1],
        );
        fs::write(repo.join("snapshot.json"), &snap).unwrap();
        let ts_doc = sign(
            json!({
                "_type": "timestamp", "spec_version": "1.0.31", "version": 5,
                "expires": "2028-01-01T00:00:00Z",
                "meta": { "snapshot.json": { "version": 5 } }
            }),
            &[&ts1],
        );
        fs::write(repo.join("timestamp.json"), &ts_doc).unwrap();

        let url = {
            let s = repo.to_string_lossy().replace('\\', "/");
            if s.starts_with('/') {
                format!("file://{s}")
            } else {
                format!("file:///{s}")
            }
        };
        let now = 1_798_000_000;
        let out = refresh_at(&url, &cache, &r1_bytes, now).unwrap();
        assert_eq!(out.root_version, 1);
        assert_eq!(out.timestamp_version, 5);
        assert!(crate::update::human_refresh(&out).contains("root v1"));

        // Rotate timestamp key in root v2: TUF §5.3.11 resets cached timestamp/snapshot
        // so version 1 signed by the new timestamp key is accepted.
        let r2_bytes = sign(root_val(2, &ts2, false), &[&r1]);
        fs::write(repo.join("2.root.json"), &r2_bytes).unwrap();
        let ts_new = sign(
            json!({
                "_type": "timestamp", "spec_version": "1.0.31", "version": 1,
                "expires": "2028-01-01T00:00:00Z",
                "meta": { "snapshot.json": { "version": 5 } }
            }),
            &[&ts2],
        );
        fs::write(repo.join("timestamp.json"), &ts_new).unwrap();
        let out2 = refresh_at(&url, &cache, &r1_bytes, now).unwrap();
        assert_eq!(out2.root_version, 2);
        assert_eq!(out2.timestamp_version, 1);

        // Wrong snapshot version in snapshot.json fails closed.
        let bad_snap = sign(
            json!({
                "_type": "snapshot", "spec_version": "1.0.31", "version": 6,
                "expires": "2028-01-01T00:00:00Z",
                "meta": { "targets.json": { "version": 5 } }
            }),
            &[&sn1],
        );
        fs::write(repo.join("snapshot.json"), &bad_snap).unwrap();
        assert!(refresh_at(&url, &cache, &r1_bytes, now).is_err());
    }
}
