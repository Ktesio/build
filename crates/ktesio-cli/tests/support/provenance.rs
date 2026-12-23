//! Offline Sigstore v0.3 test fixture generator for `ktb update` tests.
//!
//! Mints an ephemeral deterministic Fulcio-like ECDSA P-384 root CA, a P-256
//! code-signing leaf certificate with GitHub Actions Fulcio OIDC extensions, a
//! P-256 Rekor transparency log key with a valid RFC 6962 inclusion proof, C2SP
//! signed checkpoint, and SET, plus a signed DSSE SLSA v1 statement. Nothing
//! touches the network.

#![allow(dead_code)]

use std::path::Path;
use std::time::Duration;

use p256::ecdsa::signature::Signer as _;
use serde_json::json;
use x509_cert::Certificate;
use x509_cert::attr::AttributeTypeAndValue;
use x509_cert::der::asn1::{BitString, Ia5String, OctetString, UtcTime, Utf8StringRef};
use x509_cert::der::{Any, Decode, Encode, Tag};
use x509_cert::ext::Extension;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{
    BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages, SubjectAltName,
};
use x509_cert::name::{Name, RdnSequence, RelativeDistinguishedName};
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{AlgorithmIdentifierOwned, ObjectIdentifier, SubjectPublicKeyInfoOwned};
use x509_cert::time::{Time, Validity};

const INTEGRATED_TIME: i64 = 1_797_685_136; // 2026-12-19T12:58:56Z
const COMMIT_DEFAULT: &str = "49bf4b7ed9e521c7b7882c59247231861341a2f4";

/// Policy fields embedded in a generated test attestation bundle.
#[derive(Clone)]
pub struct BundleOpts {
    pub repo: String,
    pub workflow: String,
    pub source_ref: String,
    pub commit: String,
    pub issuer: String,
    pub runner_env: String,
    pub archive_name: Option<String>,
    pub archive_sha256: Option<String>,
    pub omit_sums: bool,
    pub corrupt_dsse_sig: bool,
    pub corrupt_checkpoint: bool,
    pub omit_inclusion_proof: bool,
    pub ca_seed: u8,
}

impl Default for BundleOpts {
    fn default() -> Self {
        Self {
            repo: "Ktesio/build".into(),
            workflow: ".github/workflows/release.yml".into(),
            source_ref: "refs/heads/main".into(),
            commit: COMMIT_DEFAULT.into(),
            issuer: "https://token.actions.githubusercontent.com".into(),
            runner_env: "github-hosted".into(),
            archive_name: None,
            archive_sha256: None,
            omit_sums: false,
            corrupt_dsse_sig: false,
            corrupt_checkpoint: false,
            omit_inclusion_proof: false,
            ca_seed: 1,
        }
    }
}

/// Test authority (CA + Rekor log) whose trusted root JSON can be passed to
/// `KTESIO_PROVENANCE_ROOT`.
pub struct TestAuthority {
    ca_key: p384::ecdsa::SigningKey,
    ca_cert: Certificate,
    rekor_key: p256::ecdsa::SigningKey,
    rekor_spki_der: Vec<u8>,
    rekor_log_id: [u8; 32],
}

impl TestAuthority {
    pub fn new(seed: u8) -> Self {
        let mut ca_bytes = [0u8; 48];
        ca_bytes[47] = seed.max(1);
        ca_bytes[0] = 0x11 ^ seed;
        let ca_key = p384::ecdsa::SigningKey::from_slice(&ca_bytes).unwrap();
        let ca_cert = make_ca_cert(&ca_key, seed);

        let mut rekor_bytes = [0u8; 32];
        rekor_bytes[31] = seed.wrapping_add(5).max(1);
        rekor_bytes[0] = 0x22 ^ seed;
        let rekor_key = p256::ecdsa::SigningKey::from_slice(&rekor_bytes).unwrap();
        let rekor_spki_der = ec_spki(
            "1.2.840.10045.3.1.7",
            rekor_key.verifying_key().to_sec1_point(false).as_bytes(),
        )
        .to_der()
        .unwrap();
        let rekor_log_id = sha256(&rekor_spki_der);

        Self {
            ca_key,
            ca_cert,
            rekor_key,
            rekor_spki_der,
            rekor_log_id,
        }
    }

    pub fn trusted_root_json(&self) -> String {
        let ca_der = self.ca_cert.to_der().unwrap();
        serde_json::to_string(&json!({
            "mediaType": "application/vnd.dev.sigstore.trustedroot+json;version=0.1",
            "tlogs": [{
                "baseUrl": "https://rekor.test.local",
                "hashAlgorithm": "SHA2_256",
                "publicKey": {
                    "rawBytes": b64(&self.rekor_spki_der),
                    "keyDetails": "PKIX_ECDSA_P256_SHA_256",
                    "validFor": { "start": "2020-01-01T00:00:00Z" }
                },
                "logId": { "keyId": b64(&self.rekor_log_id) }
            }],
            "certificateAuthorities": [{
                "subject": { "organization": "test.sigstore", "commonName": "test-root" },
                "uri": "https://fulcio.test.local",
                "certChain": {
                    "certificates": [{ "rawBytes": b64(&ca_der) }]
                },
                "validFor": { "start": "2020-01-01T00:00:00Z" }
            }]
        }))
        .unwrap()
    }

    /// Sign a Sigstore v0.3 bundle for `archive_name` (digest `archive_sha256`)
    /// and `sums_bytes` with the given `opts`.
    pub fn sign_bundle(
        &self,
        archive_name: &str,
        archive_sha256: &str,
        sums_bytes: &[u8],
        opts: &BundleOpts,
    ) -> String {
        let signer = if opts.ca_seed == 1 {
            self
        } else {
            // Caller can pass a separate authority for untrusted-CA tests via
            // `TestAuthority::new(opts.ca_seed).sign_bundle(...)`.
            self
        };
        let mut leaf_bytes = [0u8; 32];
        leaf_bytes[31] = 0x33;
        leaf_bytes[0] = 0x44;
        let leaf_key = p256::ecdsa::SigningKey::from_slice(&leaf_bytes).unwrap();
        let leaf_cert = make_leaf_cert(&signer.ca_key, &signer.ca_cert, &leaf_key, opts);
        let leaf_der = leaf_cert.to_der().unwrap();

        let subj_name = opts.archive_name.as_deref().unwrap_or(archive_name);
        let subj_sha = opts.archive_sha256.as_deref().unwrap_or(archive_sha256);
        let sums_sha = hex(&sha256(sums_bytes));
        let mut subjects = vec![json!({
            "name": subj_name,
            "digest": { "sha256": subj_sha }
        })];
        if !opts.omit_sums {
            subjects.push(json!({
                "name": "SHA256SUMS",
                "digest": { "sha256": sums_sha }
            }));
        }

        let statement = json!({
            "_type": "https://in-toto.io/Statement/v1",
            "subject": subjects,
            "predicateType": "https://slsa.dev/provenance/v1",
            "predicate": {
                "buildDefinition": {
                    "buildType": "https://actions.github.io/buildtypes/workflow/v1",
                    "externalParameters": {
                        "workflow": {
                            "ref": opts.source_ref,
                            "repository": format!("https://github.com/{}", opts.repo),
                            "path": opts.workflow
                        }
                    },
                    "resolvedDependencies": [{
                        "uri": format!("git+https://github.com/{}@{}", opts.repo, opts.source_ref),
                        "digest": { "gitCommit": opts.commit }
                    }]
                }
            }
        });
        let payload_bytes = serde_json::to_vec(&statement).unwrap();
        let payload_type = "application/vnd.in-toto+json";
        let pae = dsse_pae(payload_type, &payload_bytes);
        let sig: p256::ecdsa::Signature = leaf_key.sign(&pae);
        let mut dsse_sig_der = sig.to_der().as_bytes().to_vec();
        if opts.corrupt_dsse_sig {
            *dsse_sig_der.last_mut().unwrap() ^= 1;
        }
        let dsse_sig_b64 = b64(&dsse_sig_der);

        let leaf_pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            b64(&leaf_der)
        );
        let cb = json!({
            "apiVersion": "0.0.1",
            "kind": "dsse",
            "spec": {
                "payloadHash": {
                    "algorithm": "sha256",
                    "value": hex(&sha256(&payload_bytes))
                },
                "signatures": [{
                    "signature": dsse_sig_b64,
                    "verifier": b64(leaf_pem.as_bytes())
                }]
            }
        });
        let cb_bytes = serde_json::to_vec(&cb).unwrap();
        let cb_b64 = b64(&cb_bytes);

        // Single-leaf RFC 6962 Merkle tree (logIndex=0, treeSize=1, hashes=[]).
        let mut leaf_input = Vec::with_capacity(1 + cb_bytes.len());
        leaf_input.push(0x00);
        leaf_input.extend_from_slice(&cb_bytes);
        let root_hash = sha256(&leaf_input);
        let root_hash_b64 = b64(&root_hash);

        let cp_body = format!("rekor.test.local - 1\n1\n{root_hash_b64}");
        let cp_signed = format!("{cp_body}\n");
        let cp_s: p256::ecdsa::Signature = signer.rekor_key.sign(cp_signed.as_bytes());
        let mut cp_sig = cp_s.to_der().as_bytes().to_vec();
        if opts.corrupt_checkpoint {
            *cp_sig.last_mut().unwrap() ^= 1;
        }
        let mut cp_raw = Vec::with_capacity(4 + cp_sig.len());
        cp_raw.extend_from_slice(&signer.rekor_log_id[..4]);
        cp_raw.extend_from_slice(&cp_sig);
        let checkpoint_env = format!("{cp_body}\n\n\u{2014} rekor.test.local {}\n", b64(&cp_raw));

        let log_index: i64 = 1;
        let set_payload = format!(
            "{{\"body\":\"{cb_b64}\",\"integratedTime\":{INTEGRATED_TIME},\"logID\":\"{}\",\"logIndex\":{log_index}}}",
            hex(&signer.rekor_log_id)
        );
        let set_s: p256::ecdsa::Signature = signer.rekor_key.sign(set_payload.as_bytes());
        let set_sig = set_s.to_der().as_bytes().to_vec();

        let mut tlog_entry = json!({
            "logIndex": log_index.to_string(),
            "logId": { "keyId": b64(&signer.rekor_log_id) },
            "kindVersion": { "kind": "dsse", "version": "0.0.1" },
            "integratedTime": INTEGRATED_TIME.to_string(),
            "inclusionPromise": { "signedEntryTimestamp": b64(&set_sig) },
            "canonicalizedBody": cb_b64
        });
        if !opts.omit_inclusion_proof {
            tlog_entry["inclusionProof"] = json!({
                "logIndex": "0",
                "rootHash": root_hash_b64,
                "treeSize": "1",
                "hashes": [],
                "checkpoint": { "envelope": checkpoint_env }
            });
        }

        serde_json::to_string(&json!({
            "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
            "verificationMaterial": {
                "certificate": { "rawBytes": b64(&leaf_der) },
                "tlogEntries": [tlog_entry]
            },
            "dsseEnvelope": {
                "payload": b64(&payload_bytes),
                "payloadType": payload_type,
                "signatures": [{ "sig": dsse_sig_b64 }]
            }
        }))
        .unwrap()
    }
}

/// Write `trusted_root.json` at `root_path` for the default test authority (seed 1).
pub fn write_default_root(root_path: &Path) {
    let auth = TestAuthority::new(1);
    std::fs::write(root_path, auth.trusted_root_json()).unwrap();
}

/// Sign `archive` in `rel_dir` against `rel_dir/SHA256SUMS` and write `rel_dir/provenance.jsonl`
/// using the default test authority (seed 1).
pub fn sign_release_dir(rel_dir: &Path, archive: &str) {
    let archive_path = rel_dir.join(archive);
    let sums_path = rel_dir.join("SHA256SUMS");
    if !archive_path.is_file() || !sums_path.is_file() {
        return;
    }
    let archive_sha = hex(&sha256(&std::fs::read(&archive_path).unwrap()));
    let sums = std::fs::read(&sums_path).unwrap();
    let auth = TestAuthority::new(1);
    let bundle = auth.sign_bundle(archive, &archive_sha, &sums, &BundleOpts::default());
    std::fs::write(rel_dir.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
}

fn ec_spki(curve_oid: &str, uncompressed_point: &[u8]) -> SubjectPublicKeyInfoOwned {
    let curve = Any::encode_from(&ObjectIdentifier::new_unwrap(curve_oid)).unwrap();
    SubjectPublicKeyInfoOwned {
        algorithm: AlgorithmIdentifierOwned {
            oid: ObjectIdentifier::new_unwrap("1.2.840.10045.2.1"),
            parameters: Some(curve),
        },
        subject_public_key: BitString::from_bytes(uncompressed_point).unwrap(),
    }
}

fn make_name(cn: &str) -> Name {
    let oid = ObjectIdentifier::new_unwrap("2.5.4.3"); // commonName
    let value = Any::new(Tag::Utf8String, cn.as_bytes()).unwrap();
    let atv = AttributeTypeAndValue { oid, value };
    let rdn = RelativeDistinguishedName::try_from(vec![atv]).unwrap();
    let mut seq = RdnSequence::default();
    seq.push(rdn);
    Name::from_der(&seq.to_der().unwrap()).unwrap()
}

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = body.len();
    if n < 0x80 {
        out.push(n as u8);
    } else if n <= 0xff {
        out.push(0x81);
        out.push(n as u8);
    } else if n <= 0xffff {
        out.push(0x82);
        out.push((n >> 8) as u8);
        out.push(n as u8);
    } else {
        out.push(0x83);
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(parts: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(0x30, &body)
}

fn build_cert(
    serial: u8,
    issuer: &Name,
    validity: Validity,
    subject: &Name,
    spki: &SubjectPublicKeyInfoOwned,
    extensions: &[Extension],
    signer: &p384::ecdsa::SigningKey,
) -> Certificate {
    // [0] EXPLICIT INTEGER 2 (v3)
    let version = der_tlv(0xa0, &[0x02, 0x01, 0x02]);
    let serial_der = SerialNumber::from(serial).to_der().unwrap();
    let alg = alg_ecdsa_sha384();
    let alg_der = alg.to_der().unwrap();
    let issuer_der = issuer.to_der().unwrap();
    let validity_der = validity.to_der().unwrap();
    let subject_der = subject.to_der().unwrap();
    let spki_der = spki.to_der().unwrap();
    let ext_ders: Vec<Vec<u8>> = extensions.iter().map(|e| e.to_der().unwrap()).collect();
    let ext_refs: Vec<&[u8]> = ext_ders.iter().map(Vec::as_slice).collect();
    let exts_seq = der_seq(&ext_refs);
    let exts_tagged = der_tlv(0xa3, &exts_seq);

    let tbs_der = der_seq(&[
        &version,
        &serial_der,
        &alg_der,
        &issuer_der,
        &validity_der,
        &subject_der,
        &spki_der,
        &exts_tagged,
    ]);
    let sig: p384::ecdsa::Signature = p384::ecdsa::signature::Signer::sign(signer, &tbs_der);
    let sig_der = BitString::from_bytes(sig.to_der().as_bytes())
        .unwrap()
        .to_der()
        .unwrap();
    let cert_der = der_seq(&[&tbs_der, &alg_der, &sig_der]);
    Certificate::from_der(&cert_der).unwrap()
}

fn time_from_unix(secs: u64) -> Time {
    Time::from(UtcTime::from_unix_duration(Duration::from_secs(secs)).unwrap())
}

fn alg_ecdsa_sha384() -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid: ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3"),
        parameters: None,
    }
}

fn ext(oid: &str, critical: bool, value: Vec<u8>) -> Extension {
    Extension {
        extn_id: ObjectIdentifier::new_unwrap(oid),
        critical,
        extn_value: OctetString::new(value).unwrap(),
    }
}

fn der_utf8(s: &str) -> Vec<u8> {
    Utf8StringRef::new(s).unwrap().to_der().unwrap()
}

fn make_ca_cert(key: &p384::ecdsa::SigningKey, seed: u8) -> Certificate {
    let spki = ec_spki(
        "1.3.132.0.34",
        key.verifying_key().to_sec1_point(false).as_bytes(),
    );
    let name = make_name(&format!("test-fulcio-root-{seed}"));
    let validity = Validity::new(
        time_from_unix(1_577_836_800), // 2020-01-01
        time_from_unix(2_051_222_400), // 2035-01-01
    );
    let exts = vec![
        ext(
            "2.5.29.19",
            true,
            BasicConstraints {
                ca: true,
                path_len_constraint: None,
            }
            .to_der()
            .unwrap(),
        ),
        ext(
            "2.5.29.15",
            true,
            KeyUsage(KeyUsages::KeyCertSign | KeyUsages::CRLSign)
                .to_der()
                .unwrap(),
        ),
    ];
    build_cert(seed.max(1), &name, validity, &name, &spki, &exts, key)
}

fn make_leaf_cert(
    ca_key: &p384::ecdsa::SigningKey,
    ca_cert: &Certificate,
    leaf_key: &p256::ecdsa::SigningKey,
    opts: &BundleOpts,
) -> Certificate {
    let spki = ec_spki(
        "1.2.840.10045.3.1.7",
        leaf_key.verifying_key().to_sec1_point(false).as_bytes(),
    );
    let signer_uri = format!(
        "https://github.com/{}/{}@{}",
        opts.repo, opts.workflow, opts.source_ref
    );
    let repo_uri = format!("https://github.com/{}", opts.repo);
    let san = SubjectAltName(vec![GeneralName::UniformResourceIdentifier(
        Ia5String::new(&signer_uri).unwrap(),
    )]);
    let eku = ExtendedKeyUsage(vec![ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.3")]);
    let validity = Validity::new(
        time_from_unix((INTEGRATED_TIME - 60) as u64),
        time_from_unix((INTEGRATED_TIME + 600) as u64),
    );
    let empty_subject = Name::from_der(&RdnSequence::default().to_der().unwrap()).unwrap();
    let exts = vec![
        ext(
            "2.5.29.15",
            true,
            KeyUsage(KeyUsages::DigitalSignature.into())
                .to_der()
                .unwrap(),
        ),
        ext("2.5.29.37", false, eku.to_der().unwrap()),
        ext("2.5.29.17", true, san.to_der().unwrap()),
        ext("1.3.6.1.4.1.57264.1.8", false, der_utf8(&opts.issuer)),
        ext("1.3.6.1.4.1.57264.1.9", false, der_utf8(&signer_uri)),
        ext("1.3.6.1.4.1.57264.1.11", false, der_utf8(&opts.runner_env)),
        ext("1.3.6.1.4.1.57264.1.12", false, der_utf8(&repo_uri)),
        ext("1.3.6.1.4.1.57264.1.13", false, der_utf8(&opts.commit)),
        ext("1.3.6.1.4.1.57264.1.14", false, der_utf8(&opts.source_ref)),
    ];
    build_cert(
        2,
        ca_cert.tbs_certificate().subject(),
        validity,
        &empty_subject,
        &spki,
        &exts,
        ca_key,
    )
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

pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let full = data.len() / 64 * 64;
    let mut tail = data[full..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in data[..full].chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn b64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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
