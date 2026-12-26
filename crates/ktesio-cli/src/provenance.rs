//! In-process Sigstore v0.3 release provenance verifier.
//!
//! Verifies GitHub build provenance attestations (`actions/attest-build-provenance`,
//! Sigstore keyless via Fulcio + Rekor) without an external `gh` CLI or network call:
//!
//! 1. Parse `SHA256SUMS` and require a single entry matching the archive digest.
//! 2. Verify a Rekor transparency log entry against a trusted Rekor public key:
//!    RFC 6962 Merkle inclusion proof, C2SP signed checkpoint, and SET (when present).
//! 3. Verify the leaf X.509 certificate chain to a trusted Fulcio root at Rekor's
//!    `integratedTime` (not-CA, DigitalSignature, CodeSigning, CA BasicConstraints,
//!    validity windows, and cryptographic ECDSA signatures on every link).
//! 4. Verify Fulcio OIDC extensions and SAN URI for `Ktesio/build`, the release
//!    workflow `.github/workflows/release.yml`, and an allowed source ref.
//! 5. Verify the DSSE envelope signature with the leaf certificate and bind it to
//!    the verified Rekor entry (`payloadHash`, signature, verifier certificate).
//! 6. Verify the in-toto Statement v1 / SLSA Provenance v1 payload: workflow identity,
//!    matching ref, optional commit digest, and subjects covering both the archive
//!    and `SHA256SUMS`.

use std::collections::HashSet;

use ed25519_compact as ed25519;
use ktesio_model::{Error, Result};
use p256::ecdsa::signature::Verifier as _;
use p256::pkcs8::DecodePublicKey as _;
use serde::Deserialize;
use serde_json::Value;
use x509_cert::Certificate;
use x509_cert::der::asn1::Utf8StringRef;
use x509_cert::der::{Decode, Encode};
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{
    BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages, SubjectAltName,
};

/// Default repository attested by `.github/workflows/release.yml`.
pub const DEFAULT_REPO: &str = "Ktesio/build";
/// Default release workflow path within `DEFAULT_REPO`.
pub const DEFAULT_WORKFLOW_PATH: &str = ".github/workflows/release.yml";
/// GitHub Actions OIDC issuer required on Fulcio certificates.
pub const GITHUB_OIDC_ISSUER: &str = "https://token.actions.githubusercontent.com";

/// Curated Sigstore Public Good trusted root (Fulcio + Rekor, valid through 2031).
pub const EMBEDDED_TRUSTED_ROOT: &str = include_str!("sigstore_trusted_root.json");

// X.509 standard extension OIDs.
const OID_KEY_USAGE: &str = "2.5.29.15";
const OID_SAN: &str = "2.5.29.17";
const OID_BASIC_CONSTRAINTS: &str = "2.5.29.19";
const OID_EXT_KEY_USAGE: &str = "2.5.29.37";
const OID_KP_CODE_SIGNING: &str = "1.3.6.1.5.5.7.3.3";

// Fulcio certificate extension OIDs (v2 DER UTF8String, with v1 raw-UTF8 fallbacks).
const OID_FULCIO_ISSUER_V1: &str = "1.3.6.1.4.1.57264.1.1";
const OID_FULCIO_ISSUER_V2: &str = "1.3.6.1.4.1.57264.1.8";
const OID_FULCIO_BUILD_SIGNER_URI: &str = "1.3.6.1.4.1.57264.1.9";
const OID_FULCIO_RUNNER_ENV: &str = "1.3.6.1.4.1.57264.1.11";
const OID_FULCIO_SOURCE_REPO_URI: &str = "1.3.6.1.4.1.57264.1.12";
const OID_FULCIO_SOURCE_REPO_DIGEST: &str = "1.3.6.1.4.1.57264.1.13";
const OID_FULCIO_SOURCE_REPO_REF: &str = "1.3.6.1.4.1.57264.1.14";

// Signature algorithm OIDs for X.509 certificate verification.
const OID_ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";
const OID_ECDSA_SHA384: &str = "1.2.840.10045.4.3.3";
// Fixed SPKI DER header for Ed25519 (RFC 8410).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Verification policy: expected repository, release workflow, trusted source
/// refs, and optional expected git commit.
#[derive(Debug, Clone)]
pub struct Policy {
    pub repo: String,
    pub workflow_path: String,
    pub allowed_refs: Vec<String>,
    pub expected_commit: Option<String>,
}

impl Policy {
    /// Policy for a published `Ktesio/build` release version `v` (without leading `v`),
    /// matching `dec-9e3jq8`: `refs/heads/main` or hand-pushed `refs/tags/v<v>`.
    pub fn for_release(version: &str) -> Self {
        Self {
            repo: DEFAULT_REPO.into(),
            workflow_path: DEFAULT_WORKFLOW_PATH.into(),
            allowed_refs: vec!["refs/heads/main".into(), format!("refs/tags/v{version}")],
            expected_commit: None,
        }
    }
}

/// Verified provenance metadata returned when verification succeeds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct VerifiedProof {
    pub source_ref: String,
    pub commit: String,
    pub integrated_time: i64,
}

/// Parsed trusted root material (Fulcio CAs and Rekor transparency logs).
#[derive(Debug, Clone)]
pub struct TrustedRoots {
    cas: Vec<TrustedCa>,
    tlogs: Vec<TrustedTlog>,
}

impl TrustedRoots {
    /// True when no Fulcio CA or no Rekor transparency log in this root set
    /// remains valid at UTC Unix timestamp `now_unix`.
    pub(crate) fn needs_refresh_at(&self, now_unix: i64) -> bool {
        let has_valid_ca = self.cas.iter().any(|ca| {
            ca.end.is_none_or(|e| now_unix <= e)
                && ca.chain.iter().all(|cert| {
                    let na = cert
                        .tbs_certificate()
                        .validity()
                        .not_after
                        .to_unix_duration()
                        .as_secs() as i64;
                    now_unix <= na
                })
        });
        let has_valid_tlog = self
            .tlogs
            .iter()
            .any(|tl| tl.end.is_none_or(|e| now_unix <= e));
        !has_valid_ca || !has_valid_tlog
    }
}

/// Whether a provenance failure could be caused by rotated or expired trusted
/// root keys (Fulcio CA or Rekor tlog), warranting one automatic TUF refresh.
pub(crate) fn is_root_trust_error(err: &Error) -> bool {
    let msg = err.to_string();
    msg.contains("transparency log key is not in trusted root")
        || msg.contains("leaf certificate did not chain to any trusted CA")
        || msg.contains("certificate issuer mismatch at chain depth ")
        || msg.contains("CA certificate not valid at Rekor integratedTime ")
        || msg.contains("X.509 certificate signature verification failed")
        || msg.contains("Rekor checkpoint signature verification failed")
        || msg.contains("Rekor signedEntryTimestamp verification failed")
}

#[derive(Debug, Clone)]
struct TrustedCa {
    chain: Vec<Certificate>,
    start: Option<i64>,
    end: Option<i64>,
}

#[derive(Debug, Clone)]
struct TrustedTlog {
    log_id: Vec<u8>,
    key: PublicKey,
    start: Option<i64>,
    end: Option<i64>,
}

#[derive(Debug, Clone)]
enum PublicKey {
    P256(p256::ecdsa::VerifyingKey),
    P384(p384::ecdsa::VerifyingKey),
    Ed25519(ed25519::PublicKey),
}

impl PublicKey {
    fn from_spki_der(der: &[u8], hint: Option<&str>) -> Result<Self> {
        match hint {
            Some("PKIX_ECDSA_P256_SHA_256") => p256::ecdsa::VerifyingKey::from_public_key_der(der)
                .map(Self::P256)
                .map_err(|e| Error::env(format!("invalid P-256 public key: {e}"))),
            Some("PKIX_ECDSA_P384_SHA_384") => p384::ecdsa::VerifyingKey::from_public_key_der(der)
                .map(Self::P384)
                .map_err(|e| Error::env(format!("invalid P-384 public key: {e}"))),
            Some("PKIX_ED25519") => ed25519_from_spki_der(der).map(Self::Ed25519),
            Some(other) => Err(Error::env(format!("unsupported key algorithm {other:?}"))),
            None => {
                if let Ok(k) = p256::ecdsa::VerifyingKey::from_public_key_der(der) {
                    return Ok(Self::P256(k));
                }
                if let Ok(k) = p384::ecdsa::VerifyingKey::from_public_key_der(der) {
                    return Ok(Self::P384(k));
                }
                if let Ok(k) = ed25519_from_spki_der(der) {
                    return Ok(Self::Ed25519(k));
                }
                Err(Error::env("unsupported public key in certificate"))
            }
        }
    }

    fn verify(&self, msg: &[u8], sig: &[u8]) -> Result<()> {
        match self {
            Self::P256(k) => {
                let s = p256::ecdsa::DerSignature::try_from(sig)
                    .map_err(|e| Error::env(format!("malformed P-256 signature: {e}")))?;
                k.verify(msg, &s)
                    .map_err(|_| Error::env("P-256 signature verification failed"))
            }
            Self::P384(k) => {
                let s = p384::ecdsa::DerSignature::try_from(sig)
                    .map_err(|e| Error::env(format!("malformed P-384 signature: {e}")))?;
                k.verify(msg, &s)
                    .map_err(|_| Error::env("P-384 signature verification failed"))
            }
            Self::Ed25519(k) => {
                let s = ed25519::Signature::from_slice(sig)
                    .map_err(|e| Error::env(format!("malformed Ed25519 signature: {e}")))?;
                k.verify(msg, &s)
                    .map_err(|_| Error::env("Ed25519 signature verification failed"))
            }
        }
    }
}

fn ed25519_from_spki_der(der: &[u8]) -> Result<ed25519::PublicKey> {
    if der.len() == 44 && der[..12] == ED25519_SPKI_PREFIX {
        ed25519::PublicKey::from_slice(&der[12..])
            .map_err(|e| Error::env(format!("invalid Ed25519 public key: {e}")))
    } else {
        Err(Error::env("invalid Ed25519 SPKI encoding"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTrustedRoot {
    #[serde(default)]
    tlogs: Vec<RawTlog>,
    #[serde(default)]
    certificate_authorities: Vec<RawCa>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTlog {
    hash_algorithm: Option<String>,
    public_key: RawPublicKey,
    log_id: RawLogId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPublicKey {
    raw_bytes: String,
    key_details: Option<String>,
    valid_for: Option<RawTimeRange>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLogId {
    key_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCa {
    cert_chain: RawCertChain,
    valid_for: Option<RawTimeRange>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCertChain {
    certificates: Vec<RawCert>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCert {
    raw_bytes: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTimeRange {
    start: Option<String>,
    end: Option<String>,
}

/// Load the curated embedded Sigstore Public Good trusted root.
pub fn embedded_roots() -> Result<TrustedRoots> {
    parse_trusted_roots(EMBEDDED_TRUSTED_ROOT)
}

/// Parse one JSON `TrustedRoot` object or JSONL (one `TrustedRoot` per line).
pub fn parse_trusted_roots(text: &str) -> Result<TrustedRoots> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(Error::env("trusted root file is empty"));
    }
    let raw_roots: Vec<RawTrustedRoot> =
        if let Ok(single) = serde_json::from_str::<RawTrustedRoot>(trimmed) {
            vec![single]
        } else {
            let mut out = Vec::new();
            for (idx, line) in trimmed.lines().enumerate() {
                let l = line.trim();
                if l.is_empty() {
                    continue;
                }
                let r: RawTrustedRoot = serde_json::from_str(l).map_err(|e| {
                    Error::env(format!("malformed trusted root on line {}: {e}", idx + 1))
                })?;
                out.push(r);
            }
            out
        };

    let mut cas = Vec::new();
    let mut tlogs = Vec::new();
    for root in raw_roots {
        for ca in root.certificate_authorities {
            if ca.cert_chain.certificates.is_empty() {
                continue;
            }
            let mut chain = Vec::with_capacity(ca.cert_chain.certificates.len());
            for c in ca.cert_chain.certificates {
                let der = b64_decode(&c.raw_bytes)?;
                let cert = Certificate::from_der(&der)
                    .map_err(|e| Error::env(format!("malformed CA certificate: {e}")))?;
                chain.push(cert);
            }
            let (start, end) = parse_time_range(ca.valid_for.as_ref())?;
            cas.push(TrustedCa { chain, start, end });
        }
        for tl in root.tlogs {
            if tl.hash_algorithm.as_deref().unwrap_or("SHA2_256") != "SHA2_256" {
                continue;
            }
            let spki_der = b64_decode(&tl.public_key.raw_bytes)?;
            let log_id = b64_decode(&tl.log_id.key_id)?;
            if log_id.len() != 32 {
                return Err(Error::env("trusted root tlog keyId must be 32 bytes"));
            }
            let key = PublicKey::from_spki_der(&spki_der, tl.public_key.key_details.as_deref())?;
            let (start, end) = parse_time_range(tl.public_key.valid_for.as_ref())?;
            tlogs.push(TrustedTlog {
                log_id,
                key,
                start,
                end,
            });
        }
    }
    if cas.is_empty() || tlogs.is_empty() {
        return Err(Error::env(
            "trusted root must contain at least one certificate authority and one transparency log",
        ));
    }
    Ok(TrustedRoots { cas, tlogs })
}

/// Parse `SHA256SUMS` and require exactly one entry for `archive`.
pub fn parse_sums_entry(sums: &[u8], archive: &str) -> Result<String> {
    let text =
        std::str::from_utf8(sums).map_err(|_| Error::env("SHA256SUMS is not valid UTF-8"))?;
    let mut found: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((hash, rest)) = line.split_once(char::is_whitespace) else {
            return Err(Error::env(format!(
                "malformed line in SHA256SUMS: {trimmed:?}"
            )));
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::env(format!(
                "invalid SHA-256 digest in SHA256SUMS: {hash:?}"
            )));
        }
        let name = rest.trim().trim_start_matches('*');
        if name == archive {
            if found.is_some() {
                return Err(Error::env(format!(
                    "SHA256SUMS has duplicate entries for {archive}"
                )));
            }
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found.ok_or_else(|| Error::env(format!("SHA256SUMS has no line for {archive}")))
}

/// Extract one or more Sigstore bundle JSON values from either:
/// - GitHub Attestations REST API JSON (`{"attestations": [{"bundle": {...}}]}`),
/// - a single Sigstore bundle JSON object, or
/// - JSONL (one Sigstore bundle JSON object per non-empty line).
pub fn extract_bundles(raw: &[u8]) -> Result<Vec<Value>> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| Error::env("attestation bundle is not valid UTF-8"))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(Error::env("attestation bundle is empty"));
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if let Some(atts) = v.get("attestations").and_then(Value::as_array) {
            let mut out = Vec::with_capacity(atts.len());
            for item in atts {
                if let Some(b) = item.get("bundle") {
                    out.push(b.clone());
                }
            }
            if out.is_empty() {
                return Err(Error::env("attestations response contains no bundles"));
            }
            return Ok(out);
        }
        if v.is_object() {
            return Ok(vec![v]);
        }
        return Err(Error::env("attestation bundle must be a JSON object"));
    }
    let mut out = Vec::new();
    for (idx, line) in trimmed.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(l).map_err(|e| {
            Error::env(format!(
                "malformed attestation bundle on line {}: {e}",
                idx + 1
            ))
        })?;
        if !v.is_object() {
            return Err(Error::env(format!(
                "attestation bundle line {} is not a JSON object",
                idx + 1
            )));
        }
        out.push(v);
    }
    if out.is_empty() {
        return Err(Error::env("attestation bundle is empty"));
    }
    Ok(out)
}

/// Verify a downloaded release archive and `SHA256SUMS` against Sigstore
/// attestation bundle(s), trusted roots, and release policy.
pub fn verify_release(
    raw_bundles: &[u8],
    roots: &TrustedRoots,
    policy: &Policy,
    archive_name: &str,
    archive_sha256: &str,
    sums_bytes: &[u8],
) -> Result<VerifiedProof> {
    let want = parse_sums_entry(sums_bytes, archive_name)?;
    let archive_sha256 = archive_sha256.to_ascii_lowercase();
    if archive_sha256 != want {
        return Err(Error::env(format!(
            "checksum mismatch for {archive_name}: SHA256SUMS says {want}, download is {archive_sha256}"
        )));
    }
    let sums_sha256 = hex(&sha256(sums_bytes));
    let bundles = extract_bundles(raw_bundles)?;
    let mut last_err = Error::env("no attestation bundle found");
    for bundle in &bundles {
        match verify_bundle(
            bundle,
            roots,
            policy,
            archive_name,
            &archive_sha256,
            &sums_sha256,
        ) {
            Ok(proof) => return Ok(proof),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBundle {
    media_type: String,
    verification_material: RawVerificationMaterial,
    dsse_envelope: RawDsseEnvelope,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVerificationMaterial {
    certificate: Option<RawCert>,
    x509_certificate_chain: Option<RawCertChain>,
    #[serde(default)]
    tlog_entries: Vec<RawTlogEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTlogEntry {
    log_index: StringOrI64,
    log_id: RawLogId,
    integrated_time: StringOrI64,
    inclusion_promise: Option<RawInclusionPromise>,
    inclusion_proof: Option<RawInclusionProof>,
    canonicalized_body: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StringOrI64 {
    Str(String),
    Num(i64),
}

impl StringOrI64 {
    fn as_i64(&self) -> Result<i64> {
        match self {
            Self::Num(n) => Ok(*n),
            Self::Str(s) => s
                .parse::<i64>()
                .map_err(|_| Error::env(format!("invalid integer in bundle: {s:?}"))),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawInclusionPromise {
    signed_entry_timestamp: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawInclusionProof {
    log_index: StringOrI64,
    root_hash: String,
    tree_size: StringOrI64,
    hashes: Vec<String>,
    checkpoint: RawCheckpoint,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCheckpoint {
    envelope: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDsseEnvelope {
    payload: String,
    payload_type: String,
    signatures: Vec<RawDsseSig>,
}

#[derive(Deserialize)]
struct RawDsseSig {
    sig: String,
}

fn verify_bundle(
    value: &Value,
    roots: &TrustedRoots,
    policy: &Policy,
    archive_name: &str,
    archive_sha256: &str,
    sums_sha256: &str,
) -> Result<VerifiedProof> {
    let bundle: RawBundle = serde_json::from_value(value.clone())
        .map_err(|e| Error::env(format!("malformed Sigstore bundle: {e}")))?;
    if !bundle
        .media_type
        .starts_with("application/vnd.dev.sigstore.bundle")
    {
        return Err(Error::env(format!(
            "unsupported bundle mediaType {:?}",
            bundle.media_type
        )));
    }
    if bundle.dsse_envelope.payload_type != "application/vnd.in-toto+json" {
        return Err(Error::env(format!(
            "unexpected DSSE payloadType {:?}",
            bundle.dsse_envelope.payload_type
        )));
    }
    if bundle.dsse_envelope.signatures.len() != 1 {
        return Err(Error::env(format!(
            "expected exactly 1 DSSE signature, found {}",
            bundle.dsse_envelope.signatures.len()
        )));
    }

    // 1. Leaf certificate DER.
    let leaf_b64 = bundle
        .verification_material
        .certificate
        .as_ref()
        .map(|c| c.raw_bytes.as_str())
        .or_else(|| {
            bundle
                .verification_material
                .x509_certificate_chain
                .as_ref()
                .and_then(|c| c.certificates.first())
                .map(|c| c.raw_bytes.as_str())
        })
        .ok_or_else(|| Error::env("bundle has no signing certificate"))?;
    let leaf_der = b64_decode(leaf_b64)?;
    let leaf_cert = Certificate::from_der(&leaf_der)
        .map_err(|e| Error::env(format!("malformed leaf certificate: {e}")))?;

    // 2. DSSE payload and signature bytes.
    let payload_bytes = b64_decode(&bundle.dsse_envelope.payload)?;
    let dsse_sig_b64 = &bundle.dsse_envelope.signatures[0].sig;
    let dsse_sig = b64_decode(dsse_sig_b64)?;

    // 3. Verify Rekor transparency log entry (inclusion proof + checkpoint + SET + body binding).
    let integrated_time = verify_tlog_entries(
        &bundle.verification_material.tlog_entries,
        &roots.tlogs,
        &payload_bytes,
        dsse_sig_b64,
        &leaf_der,
    )?;

    // 4. Verify leaf certificate chain to a trusted Fulcio root at `integrated_time`.
    verify_cert_chain(&leaf_cert, &roots.cas, integrated_time)?;

    // 5. Verify Fulcio OIDC identity extensions and SAN URI on the leaf cert.
    let (cert_ref, cert_commit) = verify_fulcio_identity(&leaf_cert, policy)?;

    // 6. Verify DSSE PAE signature with leaf certificate's public key.
    let leaf_spki_der = leaf_cert
        .tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|e| Error::env(format!("failed to encode leaf SPKI: {e}")))?;
    let leaf_key = PublicKey::from_spki_der(&leaf_spki_der, None)?;
    let pae = dsse_pae(&bundle.dsse_envelope.payload_type, &payload_bytes);
    leaf_key
        .verify(&pae, &dsse_sig)
        .map_err(|_| Error::env("DSSE envelope signature verification failed"))?;

    // 7. Verify in-toto Statement v1 + SLSA Provenance v1 payload & subjects.
    verify_statement(
        &payload_bytes,
        policy,
        &cert_ref,
        &cert_commit,
        archive_name,
        archive_sha256,
        sums_sha256,
    )?;

    Ok(VerifiedProof {
        source_ref: cert_ref,
        commit: cert_commit,
        integrated_time,
    })
}

fn verify_tlog_entries(
    entries: &[RawTlogEntry],
    tlogs: &[TrustedTlog],
    payload_bytes: &[u8],
    dsse_sig_b64: &str,
    leaf_der: &[u8],
) -> Result<i64> {
    if entries.is_empty() {
        return Err(Error::env("bundle contains no transparency log entries"));
    }
    let mut last_err = Error::env("no matching trusted transparency log entry");
    for entry in entries {
        match verify_one_tlog(entry, tlogs, payload_bytes, dsse_sig_b64, leaf_der) {
            Ok(t) => return Ok(t),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn verify_one_tlog(
    entry: &RawTlogEntry,
    tlogs: &[TrustedTlog],
    payload_bytes: &[u8],
    dsse_sig_b64: &str,
    leaf_der: &[u8],
) -> Result<i64> {
    let log_id = b64_decode(&entry.log_id.key_id)?;
    let integrated_time = entry.integrated_time.as_i64()?;
    if integrated_time <= 0 {
        return Err(Error::env(
            "transparency log integratedTime must be positive",
        ));
    }
    let tlog = tlogs
        .iter()
        .find(|t| t.log_id == log_id && in_range(integrated_time, t.start, t.end))
        .ok_or_else(|| Error::env("transparency log key is not in trusted root"))?;

    let cb_bytes = b64_decode(&entry.canonicalized_body)?;

    // Require Merkle inclusion proof + signed checkpoint.
    let proof = entry
        .inclusion_proof
        .as_ref()
        .ok_or_else(|| Error::env("transparency log entry has no inclusion proof"))?;
    verify_inclusion_proof(proof, &cb_bytes, &log_id, &tlog.key)?;

    // Verify SET (inclusion promise) when present.
    if let Some(promise) = &entry.inclusion_promise {
        let log_index = entry.log_index.as_i64()?;
        let set_sig = b64_decode(&promise.signed_entry_timestamp)?;
        // RFC 8785 canonical JSON of Rekor SET payload (keys sorted, no spaces).
        let canonical = format!(
            "{{\"body\":\"{}\",\"integratedTime\":{},\"logID\":\"{}\",\"logIndex\":{}}}",
            entry.canonicalized_body,
            integrated_time,
            hex(&log_id),
            log_index
        );
        tlog.key
            .verify(canonical.as_bytes(), &set_sig)
            .map_err(|_| Error::env("Rekor signedEntryTimestamp verification failed"))?;
    }

    // Bind the Rekor canonicalizedBody to this DSSE payload, signature, and leaf cert.
    verify_rekor_dsse_body(&cb_bytes, payload_bytes, dsse_sig_b64, leaf_der)?;
    Ok(integrated_time)
}

fn verify_inclusion_proof(
    proof: &RawInclusionProof,
    cb_bytes: &[u8],
    log_id: &[u8],
    tlog_key: &PublicKey,
) -> Result<()> {
    let idx = proof.log_index.as_i64()?;
    let size = proof.tree_size.as_i64()?;
    if idx < 0 || size <= 0 || idx >= size {
        return Err(Error::env(
            "invalid Rekor inclusion proof index or tree size",
        ));
    }
    let expected_root = b64_decode(&proof.root_hash)?;
    if expected_root.len() != 32 {
        return Err(Error::env("invalid Rekor rootHash length"));
    }

    // RFC 6962 leaf hash: SHA-256(0x00 || entry_bytes).
    let mut leaf_input = Vec::with_capacity(1 + cb_bytes.len());
    leaf_input.push(0x00);
    leaf_input.extend_from_slice(cb_bytes);
    let mut hash = sha256(&leaf_input);

    let mut fn_idx = idx as u64;
    let mut sn = (size - 1) as u64;
    for h_b64 in &proof.hashes {
        if sn == 0 {
            return Err(Error::env("extra hashes in Rekor inclusion proof"));
        }
        let sibling = b64_decode(h_b64)?;
        if sibling.len() != 32 {
            return Err(Error::env("invalid hash length in Rekor inclusion proof"));
        }
        let mut node = [0u8; 65];
        node[0] = 0x01;
        if (fn_idx & 1) == 1 || fn_idx == sn {
            node[1..33].copy_from_slice(&sibling);
            node[33..65].copy_from_slice(&hash);
            while fn_idx != 0 && (fn_idx & 1) == 0 {
                fn_idx >>= 1;
                sn >>= 1;
            }
        } else {
            node[1..33].copy_from_slice(&hash);
            node[33..65].copy_from_slice(&sibling);
        }
        hash = sha256(&node);
        fn_idx >>= 1;
        sn >>= 1;
    }
    if sn != 0 || hash.as_slice() != expected_root.as_slice() {
        return Err(Error::env("Rekor Merkle inclusion proof failed"));
    }

    verify_checkpoint(
        &proof.checkpoint.envelope,
        size,
        &proof.root_hash,
        log_id,
        tlog_key,
    )
}

fn verify_checkpoint(
    envelope: &str,
    tree_size: i64,
    root_hash_b64: &str,
    log_id: &[u8],
    tlog_key: &PublicKey,
) -> Result<()> {
    let (body, sigs_part) = envelope
        .split_once("\n\n")
        .ok_or_else(|| Error::env("malformed Rekor checkpoint envelope"))?;
    let lines: Vec<&str> = body.lines().collect();
    if lines.len() < 3 || lines[0].is_empty() {
        return Err(Error::env("malformed Rekor checkpoint body"));
    }
    if lines[1].parse::<i64>().ok() != Some(tree_size) {
        return Err(Error::env("Rekor checkpoint tree size mismatch"));
    }
    if lines[2] != root_hash_b64 {
        return Err(Error::env("Rekor checkpoint root hash mismatch"));
    }
    if log_id.len() < 4 {
        return Err(Error::env("invalid Rekor logId"));
    }
    let signed_msg = format!("{body}\n");
    for line in sigs_part.lines() {
        let Some(rest) = line.strip_prefix('\u{2014}') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some((_origin, sig_b64)) = rest.rsplit_once(' ') else {
            continue;
        };
        let raw = b64_decode(sig_b64)?;
        if raw.len() <= 4 {
            continue;
        }
        if raw[..4] != log_id[..4] {
            continue;
        }
        if tlog_key.verify(signed_msg.as_bytes(), &raw[4..]).is_ok() {
            return Ok(());
        }
    }
    Err(Error::env("Rekor checkpoint signature verification failed"))
}

fn verify_rekor_dsse_body(
    cb_bytes: &[u8],
    payload_bytes: &[u8],
    dsse_sig_b64: &str,
    leaf_der: &[u8],
) -> Result<()> {
    let cb: Value = serde_json::from_slice(cb_bytes)
        .map_err(|e| Error::env(format!("malformed Rekor canonicalizedBody: {e}")))?;
    if cb.get("kind").and_then(Value::as_str) != Some("dsse") {
        return Err(Error::env("Rekor entry is not a DSSE attestation"));
    }
    let spec = cb
        .get("spec")
        .ok_or_else(|| Error::env("Rekor DSSE entry missing spec"))?;
    let ph_alg = spec
        .pointer("/payloadHash/algorithm")
        .and_then(Value::as_str);
    let ph_val = spec.pointer("/payloadHash/value").and_then(Value::as_str);
    if ph_alg != Some("sha256") || ph_val != Some(hex(&sha256(payload_bytes)).as_str()) {
        return Err(Error::env(
            "Rekor entry payloadHash does not match DSSE payload",
        ));
    }
    let sigs = spec
        .get("signatures")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::env("Rekor DSSE entry missing signatures"))?;
    let matched = sigs.iter().any(|s| {
        let sig_ok = s.get("signature").and_then(Value::as_str) == Some(dsse_sig_b64);
        let cert_ok = s
            .get("verifier")
            .and_then(Value::as_str)
            .and_then(|v| b64_decode(v).ok())
            .and_then(|pem_bytes| decode_pem_cert(&pem_bytes).ok())
            .is_some_and(|der| der == leaf_der);
        sig_ok && cert_ok
    });
    if !matched {
        return Err(Error::env(
            "Rekor entry signature/verifier does not match bundle DSSE signature and certificate",
        ));
    }
    Ok(())
}

fn verify_cert_chain(leaf: &Certificate, cas: &[TrustedCa], at_time: i64) -> Result<()> {
    check_cert_validity(leaf, at_time, "leaf certificate")?;
    // Leaf must not be a CA, must allow DigitalSignature, and must have CodeSigning EKU.
    if let Some(bc) = find_ext_der(leaf, OID_BASIC_CONSTRAINTS) {
        let parsed = BasicConstraints::from_der(bc)
            .map_err(|e| Error::env(format!("malformed leaf BasicConstraints: {e}")))?;
        if parsed.ca {
            return Err(Error::env("leaf certificate must not be a CA"));
        }
    }
    let ku_der = find_ext_der(leaf, OID_KEY_USAGE)
        .ok_or_else(|| Error::env("leaf certificate missing KeyUsage"))?;
    let ku = KeyUsage::from_der(ku_der)
        .map_err(|e| Error::env(format!("malformed leaf KeyUsage: {e}")))?;
    if !ku.0.contains(KeyUsages::DigitalSignature) {
        return Err(Error::env(
            "leaf certificate lacks DigitalSignature KeyUsage",
        ));
    }
    let eku_der = find_ext_der(leaf, OID_EXT_KEY_USAGE)
        .ok_or_else(|| Error::env("leaf certificate missing ExtendedKeyUsage"))?;
    let eku = ExtendedKeyUsage::from_der(eku_der)
        .map_err(|e| Error::env(format!("malformed leaf ExtendedKeyUsage: {e}")))?;
    if !eku
        .0
        .iter()
        .any(|oid| oid.to_string() == OID_KP_CODE_SIGNING)
    {
        return Err(Error::env(
            "leaf certificate lacks CodeSigning ExtendedKeyUsage",
        ));
    }

    let mut last_err = Error::env("leaf certificate did not chain to any trusted CA");
    for ca in cas {
        if !in_range(at_time, ca.start, ca.end) {
            continue;
        }
        match verify_against_ca(leaf, &ca.chain, at_time) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn verify_against_ca(leaf: &Certificate, chain: &[Certificate], at_time: i64) -> Result<()> {
    if chain.is_empty() {
        return Err(Error::env("empty trusted CA chain"));
    }
    let mut current = leaf;
    for (idx, issuer) in chain.iter().enumerate() {
        check_cert_validity(issuer, at_time, "CA certificate")?;
        check_is_ca(issuer)?;
        if current.tbs_certificate().issuer() != issuer.tbs_certificate().subject() {
            return Err(Error::env(format!(
                "certificate issuer mismatch at chain depth {idx}"
            )));
        }
        verify_cert_signature(current, issuer)?;
        current = issuer;
    }
    // Root must be self-signed.
    let root = chain.last().unwrap();
    if root.tbs_certificate().issuer() != root.tbs_certificate().subject() {
        return Err(Error::env(
            "trusted CA chain does not terminate at a self-signed root",
        ));
    }
    verify_cert_signature(root, root)?;
    Ok(())
}

fn check_cert_validity(cert: &Certificate, at_time: i64, label: &str) -> Result<()> {
    let nb = cert
        .tbs_certificate()
        .validity()
        .not_before
        .to_unix_duration()
        .as_secs() as i64;
    let na = cert
        .tbs_certificate()
        .validity()
        .not_after
        .to_unix_duration()
        .as_secs() as i64;
    if at_time < nb || at_time > na {
        return Err(Error::env(format!(
            "{label} not valid at Rekor integratedTime {at_time} (window {nb}..={na})"
        )));
    }
    Ok(())
}

fn check_is_ca(cert: &Certificate) -> Result<()> {
    let bc_der = find_ext_der(cert, OID_BASIC_CONSTRAINTS)
        .ok_or_else(|| Error::env("CA certificate missing BasicConstraints"))?;
    let bc = BasicConstraints::from_der(bc_der)
        .map_err(|e| Error::env(format!("malformed CA BasicConstraints: {e}")))?;
    if !bc.ca {
        return Err(Error::env("issuer certificate is not a CA"));
    }
    if let Some(ku_der) = find_ext_der(cert, OID_KEY_USAGE) {
        let ku = KeyUsage::from_der(ku_der)
            .map_err(|e| Error::env(format!("malformed CA KeyUsage: {e}")))?;
        if !ku.0.contains(KeyUsages::KeyCertSign) {
            return Err(Error::env("CA certificate lacks KeyCertSign KeyUsage"));
        }
    }
    Ok(())
}

fn verify_cert_signature(cert: &Certificate, issuer: &Certificate) -> Result<()> {
    let tbs = cert
        .tbs_certificate()
        .to_der()
        .map_err(|e| Error::env(format!("failed to encode TBS certificate: {e}")))?;
    let spki = issuer
        .tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|e| Error::env(format!("failed to encode issuer SPKI: {e}")))?;
    let alg = cert.signature_algorithm().oid.to_string();
    let key = match alg.as_str() {
        OID_ECDSA_SHA256 => PublicKey::from_spki_der(&spki, Some("PKIX_ECDSA_P256_SHA_256"))?,
        OID_ECDSA_SHA384 => PublicKey::from_spki_der(&spki, Some("PKIX_ECDSA_P384_SHA_384"))?,
        other => {
            return Err(Error::env(format!(
                "unsupported X.509 signature algorithm {other}"
            )));
        }
    };
    key.verify(&tbs, cert.signature().raw_bytes())
        .map_err(|_| Error::env("X.509 certificate signature verification failed"))
}

fn verify_fulcio_identity(leaf: &Certificate, policy: &Policy) -> Result<(String, String)> {
    let issuer = fulcio_string_ext(leaf, OID_FULCIO_ISSUER_V2)
        .or_else(|| fulcio_raw_utf8_ext(leaf, OID_FULCIO_ISSUER_V1))
        .ok_or_else(|| Error::env("certificate missing Fulcio OIDC issuer extension"))?;
    if issuer != GITHUB_OIDC_ISSUER {
        return Err(Error::env(format!(
            "unexpected OIDC issuer {issuer:?}, expected {GITHUB_OIDC_ISSUER:?}"
        )));
    }

    let expected_repo_uri = format!("https://github.com/{}", policy.repo);
    let repo_uri = fulcio_string_ext(leaf, OID_FULCIO_SOURCE_REPO_URI)
        .ok_or_else(|| Error::env("certificate missing Fulcio source repository URI"))?;
    if repo_uri != expected_repo_uri {
        return Err(Error::env(format!(
            "attestation repository {repo_uri:?} does not match {expected_repo_uri:?}"
        )));
    }

    let cert_ref = fulcio_string_ext(leaf, OID_FULCIO_SOURCE_REPO_REF)
        .ok_or_else(|| Error::env("certificate missing Fulcio source repository ref"))?;
    if !policy.allowed_refs.iter().any(|r| r == &cert_ref) {
        return Err(Error::env(format!(
            "attestation source ref {cert_ref:?} is not trusted (allowed: {})",
            policy.allowed_refs.join(", ")
        )));
    }

    let expected_signer_uri = format!(
        "https://github.com/{}/{}@{cert_ref}",
        policy.repo, policy.workflow_path
    );
    let signer_uri = fulcio_string_ext(leaf, OID_FULCIO_BUILD_SIGNER_URI)
        .ok_or_else(|| Error::env("certificate missing Fulcio build signer URI"))?;
    if signer_uri != expected_signer_uri {
        return Err(Error::env(format!(
            "attestation signer workflow {signer_uri:?} does not match {expected_signer_uri:?}"
        )));
    }

    let san_der = find_ext_der(leaf, OID_SAN)
        .ok_or_else(|| Error::env("certificate missing Subject Alternative Name"))?;
    let san = SubjectAltName::from_der(san_der)
        .map_err(|e| Error::env(format!("malformed Subject Alternative Name: {e}")))?;
    let san_ok = san.0.iter().any(|gn| match gn {
        GeneralName::UniformResourceIdentifier(uri) => uri.as_str() == expected_signer_uri,
        _ => false,
    });
    if !san_ok {
        return Err(Error::env(format!(
            "certificate SAN does not match {expected_signer_uri:?}"
        )));
    }

    if let Some(runner) = fulcio_string_ext(leaf, OID_FULCIO_RUNNER_ENV) {
        if runner != "github-hosted" {
            return Err(Error::env(format!(
                "attestation runner environment {runner:?} is not github-hosted"
            )));
        }
    }

    let cert_commit = fulcio_string_ext(leaf, OID_FULCIO_SOURCE_REPO_DIGEST)
        .ok_or_else(|| Error::env("certificate missing Fulcio source repository digest"))?;
    if let Some(expected_commit) = &policy.expected_commit {
        if &cert_commit != expected_commit {
            return Err(Error::env(format!(
                "attestation source commit {cert_commit:?} does not match {expected_commit:?}"
            )));
        }
    }

    Ok((cert_ref, cert_commit))
}

fn verify_statement(
    payload_bytes: &[u8],
    policy: &Policy,
    cert_ref: &str,
    cert_commit: &str,
    archive_name: &str,
    archive_sha256: &str,
    sums_sha256: &str,
) -> Result<()> {
    let stmt: Value = serde_json::from_slice(payload_bytes)
        .map_err(|e| Error::env(format!("malformed in-toto statement: {e}")))?;
    if stmt.get("_type").and_then(Value::as_str) != Some("https://in-toto.io/Statement/v1") {
        return Err(Error::env(
            "attestation payload is not an in-toto Statement v1",
        ));
    }
    if stmt.get("predicateType").and_then(Value::as_str) != Some("https://slsa.dev/provenance/v1") {
        return Err(Error::env("attestation is not SLSA Provenance v1"));
    }
    if stmt
        .pointer("/predicate/buildDefinition/buildType")
        .and_then(Value::as_str)
        != Some("https://actions.github.io/buildtypes/workflow/v1")
    {
        return Err(Error::env("unexpected SLSA buildType"));
    }

    let wf = stmt
        .pointer("/predicate/buildDefinition/externalParameters/workflow")
        .ok_or_else(|| Error::env("SLSA statement missing workflow parameters"))?;
    let expected_repo = format!("https://github.com/{}", policy.repo);
    if wf.get("repository").and_then(Value::as_str) != Some(expected_repo.as_str()) {
        return Err(Error::env("SLSA workflow repository mismatch"));
    }
    if wf.get("path").and_then(Value::as_str) != Some(policy.workflow_path.as_str()) {
        return Err(Error::env("SLSA workflow path mismatch"));
    }
    if wf.get("ref").and_then(Value::as_str) != Some(cert_ref) {
        return Err(Error::env(
            "SLSA workflow ref does not match certificate ref",
        ));
    }

    let deps = stmt
        .pointer("/predicate/buildDefinition/resolvedDependencies")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::env("SLSA statement missing resolvedDependencies"))?;
    let commit_ok = deps
        .iter()
        .any(|d| d.pointer("/digest/gitCommit").and_then(Value::as_str) == Some(cert_commit));
    if !commit_ok {
        return Err(Error::env(
            "SLSA resolvedDependencies commit does not match certificate commit",
        ));
    }

    let subjects = stmt
        .get("subject")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::env("in-toto statement missing subject list"))?;
    let mut seen = HashSet::new();
    let mut archive_matched = false;
    let mut sums_matched = false;
    for subj in subjects {
        let Some(name) = subj.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(dig) = subj.pointer("/digest/sha256").and_then(Value::as_str) else {
            continue;
        };
        if !seen.insert(name.to_string()) {
            return Err(Error::env(format!(
                "duplicate subject {name:?} in attestation statement"
            )));
        }
        if name == archive_name {
            if dig.eq_ignore_ascii_case(archive_sha256) {
                archive_matched = true;
            } else {
                return Err(Error::env(format!(
                    "attestation digest for {archive_name} ({dig}) does not match download ({archive_sha256})"
                )));
            }
        }
        if name == "SHA256SUMS" {
            if dig.eq_ignore_ascii_case(sums_sha256) {
                sums_matched = true;
            } else {
                return Err(Error::env(format!(
                    "attestation digest for SHA256SUMS ({dig}) does not match download ({sums_sha256})"
                )));
            }
        }
    }
    if !archive_matched {
        return Err(Error::env(format!(
            "attestation does not cover {archive_name}"
        )));
    }
    if !sums_matched {
        return Err(Error::env("attestation does not cover SHA256SUMS"));
    }
    Ok(())
}

fn find_ext_der<'a>(cert: &'a Certificate, oid: &str) -> Option<&'a [u8]> {
    cert.tbs_certificate()
        .extensions()?
        .iter()
        .find_map(|ext| (ext.extn_id.to_string() == oid).then_some(ext.extn_value.as_bytes()))
}

fn fulcio_string_ext(cert: &Certificate, oid: &str) -> Option<String> {
    let raw = find_ext_der(cert, oid)?;
    Utf8StringRef::from_der(raw)
        .ok()
        .map(|s| s.as_str().to_string())
}

fn fulcio_raw_utf8_ext(cert: &Certificate, oid: &str) -> Option<String> {
    let raw = find_ext_der(cert, oid)?;
    std::str::from_utf8(raw).ok().map(String::from)
}

fn dsse_pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let header = format!(
        "DSSEv1 {} {} {} ",
        payload_type.len(),
        payload_type,
        payload.len()
    );
    let mut out = Vec::with_capacity(header.len() + payload.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(payload);
    out
}

fn decode_pem_cert(pem_bytes: &[u8]) -> Result<Vec<u8>> {
    let text = std::str::from_utf8(pem_bytes)
        .map_err(|_| Error::env("Rekor verifier PEM is not valid UTF-8"))?;
    let mut b64 = String::new();
    let mut in_body = false;
    for line in text.lines() {
        let l = line.trim();
        if l == "-----BEGIN CERTIFICATE-----" {
            in_body = true;
            continue;
        }
        if l == "-----END CERTIFICATE-----" {
            break;
        }
        if in_body {
            b64.push_str(l);
        }
    }
    if b64.is_empty() {
        return Err(Error::env("Rekor verifier PEM has no CERTIFICATE block"));
    }
    b64_decode(&b64)
}

fn in_range(t: i64, start: Option<i64>, end: Option<i64>) -> bool {
    start.is_none_or(|s| t >= s) && end.is_none_or(|e| t <= e)
}

fn parse_time_range(r: Option<&RawTimeRange>) -> Result<(Option<i64>, Option<i64>)> {
    let Some(r) = r else {
        return Ok((None, None));
    };
    let start = r.start.as_deref().map(parse_rfc3339_utc).transpose()?;
    let end = r.end.as_deref().map(parse_rfc3339_utc).transpose()?;
    Ok((start, end))
}

/// Parse an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.frac](Z|+HH:MM|-HH:MM)`) into Unix seconds.
pub(crate) fn parse_rfc3339_utc(s: &str) -> Result<i64> {
    let (body, offset_secs) = if let Some(b) = s.strip_suffix('Z') {
        (b, 0i64)
    } else if s.len() > 6 && matches!(s.as_bytes()[s.len() - 6], b'+' | b'-') {
        let split = s.len() - 6;
        let sign = if s.as_bytes()[split] == b'+' {
            1i64
        } else {
            -1
        };
        let (oh, om) = s[split + 1..]
            .split_once(':')
            .ok_or_else(|| Error::env(format!("malformed timezone offset: {s:?}")))?;
        let oh: i64 = oh.parse().map_err(|_| Error::env("bad offset hour"))?;
        let om: i64 = om.parse().map_err(|_| Error::env("bad offset minute"))?;
        if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
            return Err(Error::env(format!("out-of-range timezone offset: {s:?}")));
        }
        (&s[..split], sign * (oh * 3600 + om * 60))
    } else {
        return Err(Error::env(format!(
            "timestamp must end with Z or ±HH:MM: {s:?}"
        )));
    };
    let (date, time) = body
        .split_once('T')
        .ok_or_else(|| Error::env(format!("malformed timestamp: {s:?}")))?;
    let time = time.split_once('.').map_or(time, |(t, _)| t);
    let dp: Vec<&str> = date.split('-').collect();
    let tp: Vec<&str> = time.split(':').collect();
    if dp.len() != 3 || tp.len() != 3 {
        return Err(Error::env(format!("malformed timestamp: {s:?}")));
    }
    let y: i64 = dp[0].parse().map_err(|_| Error::env("bad year"))?;
    let m: i64 = dp[1].parse().map_err(|_| Error::env("bad month"))?;
    let d: i64 = dp[2].parse().map_err(|_| Error::env("bad day"))?;
    let hh: i64 = tp[0].parse().map_err(|_| Error::env("bad hour"))?;
    let mm: i64 = tp[1].parse().map_err(|_| Error::env("bad minute"))?;
    let ss: i64 = tp[2].parse().map_err(|_| Error::env("bad second"))?;
    if !(1..=12).contains(&m)
        || !(1..=31).contains(&d)
        || !(0..=23).contains(&hh)
        || !(0..=59).contains(&mm)
        || !(0..=60).contains(&ss)
    {
        return Err(Error::env(format!("out-of-range timestamp: {s:?}")));
    }
    // Howard Hinnant's civil-from-days inverse (UTC days since 1970-01-01).
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Ok(days * 86_400 + hh * 3_600 + mm * 60 + ss - offset_secs)
}

/// Strict standard base64 decoder (RFC 4648) with no external dependency.
pub(crate) fn b64_decode(input: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return Err(Error::env("invalid base64 length"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks_exact(4) {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])?;
                out.push((c << 6) | d);
            } else if (c & 0x03) != 0 {
                return Err(Error::env("non-canonical base64 padding"));
            }
        } else if chunk[3] != b'=' {
            return Err(Error::env("invalid base64 padding"));
        } else if (b & 0x0f) != 0 {
            return Err(Error::env("non-canonical base64 padding"));
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Result<u8> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(Error::env("invalid base64 character")),
    }
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    crate::update::sha256(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const V036_COMMIT: &str = "49bf4b7ed9e521c7b7882c59247231861341a2f4";
    const V036_ARCHIVE: &str = "ktb-v0.0.36-aarch64-apple-darwin.tar.gz";
    const V036_ARCHIVE_SHA: &str =
        "6a8878f00be35dfaf8268ceb28be17c385430ef88155cce2b58c61fb20ddf016";

    fn fixture(name: &str) -> Vec<u8> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/fixtures/provenance")
            .join(name);
        let raw = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        // Normalize CRLF on Windows checkouts back to signed LF bytes.
        let s = String::from_utf8(raw).unwrap().replace("\r\n", "\n");
        s.into_bytes()
    }

    fn v036_policy() -> Policy {
        let mut p = Policy::for_release("0.0.36");
        p.expected_commit = Some(V036_COMMIT.into());
        p
    }

    /// int-9fskdp#ac1, int-9fskdp#ac3: real v0.0.36 release bundle verifies
    /// offline against both the embedded root and the full fixture root file.
    #[test]
    fn provenance_verifies_v036_fixture_offline() {
        let sums = fixture("SHA256SUMS");
        let bundle = fixture("bundle.jsonl");
        let roots_text = String::from_utf8(fixture("trusted_root.jsonl")).unwrap();

        let embedded = embedded_roots().expect("embedded root parses");
        let proof = verify_release(
            &bundle,
            &embedded,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .expect("v0.0.36 verifies against embedded root");
        assert_eq!(proof.source_ref, "refs/heads/main");
        assert_eq!(proof.commit, V036_COMMIT);
        assert_eq!(proof.integrated_time, 1_797_685_136);

        // Also verifies against multi-line trusted_root.jsonl and API wrapper format.
        let multi = parse_trusted_roots(&roots_text).expect("fixture roots parse");
        let api_json = format!(
            "{{\"attestations\":[{{\"bundle\":{}}}]}}",
            String::from_utf8_lossy(&bundle).trim()
        );
        let proof2 = verify_release(
            api_json.as_bytes(),
            &multi,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .expect("v0.0.36 verifies via GitHub API response format");
        assert_eq!(proof2, proof);
    }

    #[test]
    fn needs_refresh_and_root_trust_error_and_rfc3339_offsets() {
        let embedded = embedded_roots().unwrap();
        assert!(!embedded.needs_refresh_at(1_798_000_000)); // 2026
        assert!(embedded.needs_refresh_at(2_000_000_000)); // 2033 (past Fulcio CA not_after 2031)

        assert!(is_root_trust_error(&Error::env(
            "transparency log key is not in trusted root"
        )));
        assert!(is_root_trust_error(&Error::env(
            "leaf certificate did not chain to any trusted CA"
        )));
        assert!(!is_root_trust_error(&Error::env(
            "checksum mismatch for archive"
        )));

        assert_eq!(
            parse_rfc3339_utc("2021-12-18T13:28:12.99008-06:00").unwrap(),
            parse_rfc3339_utc("2021-12-18T19:28:12Z").unwrap()
        );
        assert_eq!(
            parse_rfc3339_utc("2026-01-01T02:30:00+02:30").unwrap(),
            parse_rfc3339_utc("2026-01-01T00:00:00Z").unwrap()
        );
        assert!(parse_rfc3339_utc("2026-01-01T00:00:00").is_err());
    }

    /// int-9fskdp#ac2, int-9fskdp#ac3: every tampered, mismatched, or malformed
    /// input fails closed with a clear diagnostic.
    #[test]
    fn provenance_rejects_every_failure_mode() {
        let sums = fixture("SHA256SUMS");
        let bundle = fixture("bundle.jsonl");
        let roots = embedded_roots().unwrap();

        // 1. Tampered archive digest.
        let err = verify_release(
            &bundle,
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            &"0".repeat(64),
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"), "{err}");

        // 2. Tampered SHA256SUMS bytes (even with matching archive digest).
        let mut changed_sums = sums.clone();
        changed_sums.push(b'\n');
        let err = verify_release(
            &bundle,
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &changed_sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("SHA256SUMS"), "{err}");

        // 3. Wrong repository.
        let mut p = v036_policy();
        p.repo = "Ktesio/other".into();
        let err =
            verify_release(&bundle, &roots, &p, V036_ARCHIVE, V036_ARCHIVE_SHA, &sums).unwrap_err();
        assert!(err.to_string().contains("repository"), "{err}");

        // 4. Wrong workflow.
        let mut p = v036_policy();
        p.workflow_path = ".github/workflows/ci.yml".into();
        let err =
            verify_release(&bundle, &roots, &p, V036_ARCHIVE, V036_ARCHIVE_SHA, &sums).unwrap_err();
        assert!(err.to_string().contains("workflow"), "{err}");

        // 5. Wrong source ref.
        let mut p = v036_policy();
        p.allowed_refs = vec!["refs/heads/develop".into()];
        let err =
            verify_release(&bundle, &roots, &p, V036_ARCHIVE, V036_ARCHIVE_SHA, &sums).unwrap_err();
        assert!(err.to_string().contains("source ref"), "{err}");

        // 6. Wrong commit.
        let mut p = v036_policy();
        p.expected_commit = Some("0".repeat(40));
        let err =
            verify_release(&bundle, &roots, &p, V036_ARCHIVE, V036_ARCHIVE_SHA, &sums).unwrap_err();
        assert!(err.to_string().contains("commit"), "{err}");

        // 7. Replayed archive version (asking for v0.0.99 with v0.0.36 bundle).
        let fake_sums = format!("{V036_ARCHIVE_SHA}  ktb-v0.0.99-aarch64-apple-darwin.tar.gz\n");
        let err = verify_release(
            &bundle,
            &roots,
            &Policy::for_release("0.0.99"),
            "ktb-v0.0.99-aarch64-apple-darwin.tar.gz",
            V036_ARCHIVE_SHA,
            fake_sums.as_bytes(),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("does not cover") || err.to_string().contains("SHA256SUMS"),
            "{err}"
        );

        // 8. Forged DSSE signature (bit flip).
        let mut forged: Value = serde_json::from_slice(&bundle).unwrap();
        let sig_str = forged["dsseEnvelope"]["signatures"][0]["sig"]
            .as_str()
            .unwrap();
        let mut sig_raw = b64_decode(sig_str).unwrap();
        *sig_raw.last_mut().unwrap() ^= 1;
        forged["dsseEnvelope"]["signatures"][0]["sig"] = Value::String(b64_encode(&sig_raw));
        let forged_bytes = serde_json::to_vec(&forged).unwrap();
        let err = verify_release(
            &forged_bytes,
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("signature") || err.to_string().contains("Rekor"),
            "{err}"
        );

        // 9. Missing inclusion proof.
        let mut no_proof: Value = serde_json::from_slice(&bundle).unwrap();
        no_proof["verificationMaterial"]["tlogEntries"][0]
            .as_object_mut()
            .unwrap()
            .remove("inclusionProof");
        let err = verify_release(
            &serde_json::to_vec(&no_proof).unwrap(),
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("inclusion proof"), "{err}");

        // 10. Tampered Merkle proof hash.
        let mut bad_merkle: Value = serde_json::from_slice(&bundle).unwrap();
        bad_merkle["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["hashes"][0] =
            Value::String(b64_encode(&[0u8; 32]));
        let err = verify_release(
            &serde_json::to_vec(&bad_merkle).unwrap(),
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("Merkle"), "{err}");

        // 11. Tampered SET (inclusionPromise).
        let mut bad_set: Value = serde_json::from_slice(&bundle).unwrap();
        let set_str = bad_set["verificationMaterial"]["tlogEntries"][0]["inclusionPromise"]
            ["signedEntryTimestamp"]
            .as_str()
            .unwrap();
        let mut set_raw = b64_decode(set_str).unwrap();
        *set_raw.last_mut().unwrap() ^= 1;
        bad_set["verificationMaterial"]["tlogEntries"][0]["inclusionPromise"]["signedEntryTimestamp"] =
            Value::String(b64_encode(&set_raw));
        let err = verify_release(
            &serde_json::to_vec(&bad_set).unwrap(),
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("signedEntryTimestamp"), "{err}");

        // 12. Malformed bundle / empty bundle / malformed roots.
        assert!(
            verify_release(
                b"{",
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );
        assert!(
            verify_release(
                b"",
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );
        assert!(parse_trusted_roots("{").is_err());
        assert!(parse_trusted_roots("").is_err());

        // 13. Duplicate entry in SHA256SUMS.
        let dup =
            format!("{V036_ARCHIVE_SHA}  {V036_ARCHIVE}\n{V036_ARCHIVE_SHA} *{V036_ARCHIVE}\n");
        let err = parse_sums_entry(dup.as_bytes(), V036_ARCHIVE).unwrap_err();
        assert!(err.to_string().contains("duplicate"), "{err}");

        // 14. Tampered checkpoint envelope (tree size, root hash, signature).
        let mut bad_cp: Value = serde_json::from_slice(&bundle).unwrap();
        let cp = bad_cp["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]
            ["envelope"]
            .as_str()
            .unwrap()
            .to_string();
        bad_cp["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]["envelope"] =
            Value::String(cp.replace("141036576", "141036577"));
        let err = verify_release(
            &serde_json::to_vec(&bad_cp).unwrap(),
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("tree size"), "{err}");

        let mut bad_cp_sig: Value = serde_json::from_slice(&bundle).unwrap();
        let mut flipped = cp.clone();
        let idx = flipped.len() - 10;
        let repl = if &flipped[idx..idx + 1] == "A" {
            "B"
        } else {
            "A"
        };
        flipped.replace_range(idx..idx + 1, repl);
        bad_cp_sig["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]["envelope"] =
            Value::String(flipped);
        let err = verify_release(
            &serde_json::to_vec(&bad_cp_sig).unwrap(),
            &roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("checkpoint"), "{err}");

        // 15. Tampered bundle metadata (mediaType, payloadType, sig count, missing cert, empty tlog).
        let mut bad_mt: Value = serde_json::from_slice(&bundle).unwrap();
        bad_mt["mediaType"] = Value::String("application/json".into());
        assert!(
            verify_release(
                &serde_json::to_vec(&bad_mt).unwrap(),
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );

        let mut bad_pt: Value = serde_json::from_slice(&bundle).unwrap();
        bad_pt["dsseEnvelope"]["payloadType"] = Value::String("text/plain".into());
        assert!(
            verify_release(
                &serde_json::to_vec(&bad_pt).unwrap(),
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );

        let mut bad_sigs: Value = serde_json::from_slice(&bundle).unwrap();
        bad_sigs["dsseEnvelope"]["signatures"] = serde_json::json!([]);
        assert!(
            verify_release(
                &serde_json::to_vec(&bad_sigs).unwrap(),
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );

        let mut no_cert: Value = serde_json::from_slice(&bundle).unwrap();
        no_cert["verificationMaterial"]
            .as_object_mut()
            .unwrap()
            .remove("certificate");
        assert!(
            verify_release(
                &serde_json::to_vec(&no_cert).unwrap(),
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );

        let mut no_tlog: Value = serde_json::from_slice(&bundle).unwrap();
        no_tlog["verificationMaterial"]["tlogEntries"] = serde_json::json!([]);
        assert!(
            verify_release(
                &serde_json::to_vec(&no_tlog).unwrap(),
                &roots,
                &v036_policy(),
                V036_ARCHIVE,
                V036_ARCHIVE_SHA,
                &sums
            )
            .is_err()
        );

        // 16. Untrusted CA root (expired validFor window excludes the matching CA).
        let mut expired_roots = roots.clone();
        for ca in &mut expired_roots.cas {
            ca.end = Some(1);
        }
        let err = verify_release(
            &bundle,
            &expired_roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("trusted CA"), "{err}");

        // 17. Untrusted tlog key.
        let mut bad_tlog_roots = roots.clone();
        bad_tlog_roots.tlogs.clear();
        let err = verify_release(
            &bundle,
            &bad_tlog_roots,
            &v036_policy(),
            V036_ARCHIVE,
            V036_ARCHIVE_SHA,
            &sums,
        )
        .unwrap_err();
        assert!(err.to_string().contains("transparency log"), "{err}");
    }

    #[test]
    fn provenance_helpers_cover_ed25519_time_base64_and_parsers() {
        // Ed25519 SPKI parsing and verification (for Rekor v2 tlog keys).
        let kp = ed25519::KeyPair::from_seed(ed25519::Seed::new([7u8; 32]));
        let mut spki = Vec::from(ED25519_SPKI_PREFIX);
        spki.extend_from_slice(kp.pk.as_ref());
        let pk = PublicKey::from_spki_der(&spki, Some("PKIX_ED25519")).unwrap();
        let sig = kp.sk.sign(b"checkpoint-body\n", None);
        pk.verify(b"checkpoint-body\n", sig.as_ref()).unwrap();
        assert!(pk.verify(b"tampered\n", sig.as_ref()).is_err());
        assert!(PublicKey::from_spki_der(&spki, None).is_ok());
        assert!(PublicKey::from_spki_der(&[1, 2, 3], Some("PKIX_ED25519")).is_err());
        assert!(PublicKey::from_spki_der(&spki, Some("UNKNOWN")).is_err());
        assert!(PublicKey::from_spki_der(&[1, 2, 3], None).is_err());

        // RFC 3339 UTC parsing.
        assert_eq!(parse_rfc3339_utc("1970-01-01T00:00:00Z").unwrap(), 0);
        assert_eq!(
            parse_rfc3339_utc("2022-12-31T23:59:59.999Z").unwrap(),
            1_672_531_199
        );
        assert_eq!(
            parse_rfc3339_utc("2024-02-29T12:00:00Z").unwrap(),
            1_709_208_000
        );
        assert!(parse_rfc3339_utc("2024-01-01T00:00:00").is_err());
        assert!(parse_rfc3339_utc("2024-01-01T00:00:00+25:00").is_err());
        assert!(parse_rfc3339_utc("2024-13-01T00:00:00Z").is_err());
        assert!(parse_rfc3339_utc("not-a-dateZ").is_err());

        // Base64 decoding edge cases.
        assert_eq!(b64_decode("Zm9v").unwrap(), b"foo");
        assert_eq!(b64_decode("Zm8=").unwrap(), b"fo");
        assert_eq!(b64_decode("Zg==").unwrap(), b"f");
        assert!(b64_decode("abc").is_err());
        assert!(b64_decode("Zg=a").is_err());
        assert!(b64_decode("!!!!").is_err());

        // SHA256SUMS parser edge cases.
        assert!(parse_sums_entry(b"not-a-valid-line", "a").is_err());
        assert!(parse_sums_entry(b"short  a\n", "a").is_err());
        assert!(parse_sums_entry(&[0xff, 0xfe], "a").is_err());

        // Bundle extractor edge cases.
        assert!(extract_bundles(b"{\"attestations\":[]}").is_err());
        assert!(extract_bundles(b"[1,2,3]").is_err());
        assert!(extract_bundles(b"{\"a\":1}\n{\"b\":2}\n").unwrap().len() == 2);
        assert!(extract_bundles(b"123\n456\n").is_err());
        assert!(decode_pem_cert(b"no pem block here").is_err());
    }

    fn b64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let n = ((chunk[0] as u32) << 16)
                | ((*chunk.get(1).unwrap_or(&0) as u32) << 8)
                | (*chunk.get(2).unwrap_or(&0) as u32);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }
}
