//! int-tgaz61#ac1: Offline end-to-end tests for signed Sigstore TUF root refresh
//! (`ktb update --refresh-roots`) — multi-hop rotation, rollback protection,
//! expiry rejection, threshold & duplicate-keyid verification, and target integrity.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ed25519_compact::{KeyPair, Seed};
use serde_json::{Value, json};

const KTB: &str = env!("CARGO_BIN_EXE_ktb");
const NOW: i64 = 1_798_000_000; // 2026-12-23T...

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "ktb-tuf-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    // Minimal inline SHA-256 (FIPS 180-4) so the test needs no extra crates.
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
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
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
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn kp(seed_byte: u8) -> (String, KeyPair) {
    let pair = KeyPair::from_seed(Seed::new([seed_byte; 32]));
    let id = hex(&sha256(pair.pk.as_ref()));
    (id, pair)
}

fn key_obj(kp: &KeyPair) -> Value {
    json!({
        "keytype": "ed25519",
        "scheme": "ed25519",
        "keyval": { "public": hex(kp.pk.as_ref()) }
    })
}

fn olpc_canon(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Value::Number(n) => out.extend_from_slice(n.to_string().as_bytes()),
        Value::String(s) => {
            out.push(b'"');
            for &b in s.as_bytes() {
                if b == b'\\' || b == b'"' {
                    out.push(b'\\');
                }
                out.push(b);
            }
            out.push(b'"');
        }
        Value::Array(arr) => {
            out.push(b'[');
            for (i, x) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                olpc_canon(x, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push(b'{');
            for (i, (k, val)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                olpc_canon(&Value::String(k.clone()), out);
                out.push(b':');
                olpc_canon(val, out);
            }
            out.push(b'}');
        }
    }
}

fn sign_doc(signed: Value, signers: &[&(String, KeyPair)]) -> Vec<u8> {
    let mut payload = Vec::new();
    olpc_canon(&signed, &mut payload);
    let sigs: Vec<Value> = signers
        .iter()
        .map(|(id, pair)| {
            let sig = pair.sk.sign(&payload, None);
            json!({ "keyid": id, "sig": hex(sig.as_ref()) })
        })
        .collect();
    serde_json::to_vec(&json!({ "signatures": sigs, "signed": signed })).unwrap()
}

fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn sample_trusted_root() -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sigstore_trusted_root.json");
    fs::read(p).unwrap()
}

struct RepoFixture {
    r1: (String, KeyPair),
    r2: (String, KeyPair),
    r3: (String, KeyPair),
    r4: (String, KeyPair),
    ts: (String, KeyPair),
    sn: (String, KeyPair),
    tg: (String, KeyPair),
}

impl RepoFixture {
    fn new() -> Self {
        Self {
            r1: kp(1),
            r2: kp(2),
            r3: kp(3),
            r4: kp(4),
            ts: kp(5),
            sn: kp(6),
            tg: kp(7),
        }
    }

    fn root_signed(
        &self,
        version: u64,
        expires: &str,
        root_keys: &[&(String, KeyPair)],
        threshold: usize,
    ) -> Value {
        let mut keys = serde_json::Map::new();
        for (id, pair) in root_keys {
            keys.insert(id.clone(), key_obj(pair));
        }
        keys.insert(self.ts.0.clone(), key_obj(&self.ts.1));
        keys.insert(self.sn.0.clone(), key_obj(&self.sn.1));
        keys.insert(self.tg.0.clone(), key_obj(&self.tg.1));
        json!({
            "_type": "root",
            "spec_version": "1.0.31",
            "consistent_snapshot": true,
            "version": version,
            "expires": expires,
            "keys": keys,
            "roles": {
                "root": { "keyids": root_keys.iter().map(|k| &k.0).collect::<Vec<_>>(), "threshold": threshold },
                "timestamp": { "keyids": [&self.ts.0], "threshold": 1 },
                "snapshot": { "keyids": [&self.sn.0], "threshold": 1 },
                "targets": { "keyids": [&self.tg.0], "threshold": 1 }
            }
        })
    }

    fn write_chain(
        &self,
        repo_dir: &Path,
        ts_ver: u64,
        snap_ver: u64,
        targ_ver: u64,
        expires: &str,
        target_bytes: &[u8],
    ) -> String {
        fs::create_dir_all(repo_dir.join("targets")).unwrap();
        let target_sha = hex(&sha256(target_bytes));
        fs::write(
            repo_dir.join(format!("targets/{target_sha}.trusted_root.json")),
            target_bytes,
        )
        .unwrap();

        let targ_doc = sign_doc(
            json!({
                "_type": "targets",
                "spec_version": "1.0.31",
                "version": targ_ver,
                "expires": expires,
                "targets": {
                    "trusted_root.json": {
                        "length": target_bytes.len(),
                        "hashes": { "sha256": target_sha }
                    }
                }
            }),
            &[&self.tg],
        );
        let targ_sha = hex(&sha256(&targ_doc));
        fs::write(repo_dir.join(format!("{targ_ver}.targets.json")), &targ_doc).unwrap();

        let snap_doc = sign_doc(
            json!({
                "_type": "snapshot",
                "spec_version": "1.0.31",
                "version": snap_ver,
                "expires": expires,
                "meta": {
                    "targets.json": {
                        "version": targ_ver,
                        "length": targ_doc.len(),
                        "hashes": { "sha256": targ_sha }
                    }
                }
            }),
            &[&self.sn],
        );
        let snap_sha = hex(&sha256(&snap_doc));
        fs::write(
            repo_dir.join(format!("{snap_ver}.snapshot.json")),
            &snap_doc,
        )
        .unwrap();

        let ts_doc = sign_doc(
            json!({
                "_type": "timestamp",
                "spec_version": "1.0.31",
                "version": ts_ver,
                "expires": expires,
                "meta": {
                    "snapshot.json": {
                        "version": snap_ver,
                        "length": snap_doc.len(),
                        "hashes": { "sha256": snap_sha }
                    }
                }
            }),
            &[&self.ts],
        );
        fs::write(repo_dir.join("timestamp.json"), &ts_doc).unwrap();
        target_sha
    }
}

fn run_refresh(
    home: &Path,
    repo: &Path,
    root: &Path,
    now: i64,
    extra: &[&str],
) -> std::process::Output {
    Command::new(KTB)
        .args(["update", "--refresh-roots"])
        .args(extra)
        .env("KTESIO_HOME", home)
        .env("KTESIO_TUF_REPO", file_url(repo))
        .env("KTESIO_TUF_ROOT", root)
        .env("KTESIO_TUF_NOW", now.to_string())
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .output()
        .unwrap()
}

#[test]
fn refresh_roots_walks_multi_hop_rotation_and_rejects_rollback_expiry_and_bad_sigs() {
    let tmp = Tmp::new("full");
    let home = tmp.0.join("home");
    let repo = tmp.0.join("repo");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&repo).unwrap();

    let fx = RepoFixture::new();
    let tr_bytes = sample_trusted_root();

    // v1 root (2-of-3: r1, r2, r3) — already expired, must rotate through v2 -> v3!
    let r1_doc = sign_doc(
        fx.root_signed(1, "2025-01-01T00:00:00Z", &[&fx.r1, &fx.r2, &fx.r3], 2),
        &[&fx.r1, &fx.r2],
    );
    let bootstrap_path = tmp.0.join("bootstrap.root.json");
    fs::write(&bootstrap_path, &r1_doc).unwrap();
    fs::write(repo.join("1.root.json"), &r1_doc).unwrap();

    // v2 root rotates r3 -> r4 (signed by r1, r2 from v1 and r1, r4 from v2).
    let r2_doc = sign_doc(
        fx.root_signed(2, "2026-01-01T00:00:00Z", &[&fx.r1, &fx.r2, &fx.r4], 2),
        &[&fx.r1, &fx.r2, &fx.r4],
    );
    fs::write(repo.join("2.root.json"), &r2_doc).unwrap();

    // v3 root valid through 2028.
    let r3_doc = sign_doc(
        fx.root_signed(3, "2028-01-01T00:00:00Z", &[&fx.r1, &fx.r2, &fx.r4], 2),
        &[&fx.r2, &fx.r4],
    );
    fs::write(repo.join("3.root.json"), &r3_doc).unwrap();

    let want_sha = fx.write_chain(&repo, 2, 2, 2, "2028-01-01T00:00:00Z", &tr_bytes);

    // 1. Multi-hop refresh succeeds and writes cached trusted_root.json.
    let o = run_refresh(&home, &repo, &bootstrap_path, NOW, &["--json"]);
    assert!(
        o.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let out: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(out["root_version"], 3);
    assert_eq!(out["timestamp_version"], 2);
    assert_eq!(out["snapshot_version"], 2);
    assert_eq!(out["targets_version"], 2);
    assert_eq!(out["target_sha256"], want_sha);
    let cached_tr = home.join("tuf/trusted_root.json");
    assert_eq!(fs::read(&cached_tr).unwrap(), tr_bytes);

    // 2. Rollback rejection: serving timestamp v1 after v2 fails closed and preserves cache.
    fx.write_chain(&repo, 1, 2, 2, "2028-01-01T00:00:00Z", &tr_bytes);
    let o = run_refresh(&home, &repo, &bootstrap_path, NOW, &["--json"]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("TUF rollback detected"), "{err}");
    assert_eq!(fs::read(&cached_tr).unwrap(), tr_bytes);

    // 3. Expiry rejection: clock past 2028 fails closed.
    fx.write_chain(&repo, 3, 3, 3, "2028-01-01T00:00:00Z", &tr_bytes);
    let o = run_refresh(&home, &repo, &bootstrap_path, 1_900_000_000, &["--json"]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("expired"), "{err}");

    // 4. Duplicate keyid replay (same key signed twice for threshold 2) on v4 root fails closed.
    let dup_r4 = sign_doc(
        fx.root_signed(4, "2029-01-01T00:00:00Z", &[&fx.r1, &fx.r2, &fx.r4], 2),
        &[&fx.r1, &fx.r1],
    );
    fs::write(repo.join("4.root.json"), &dup_r4).unwrap();
    let o = run_refresh(&home, &repo, &bootstrap_path, NOW, &["--json"]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("verified 1 of 2 required"), "{err}");
    fs::remove_file(repo.join("4.root.json")).unwrap();

    // 5. Tampered target bytes (same length, bad SHA-256) fail closed and leave cache untouched.
    let mut bad = tr_bytes.clone();
    bad[0] = b' ';
    fs::write(
        repo.join(format!("targets/{want_sha}.trusted_root.json")),
        &bad,
    )
    .unwrap();
    let o = run_refresh(&home, &repo, &bootstrap_path, NOW, &["--json"]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("SHA-256 mismatch"), "{err}");
    assert_eq!(fs::read(&cached_tr).unwrap(), tr_bytes);

    // 6. Conflicting CLI flags fail with usage exit code 2.
    let o = run_refresh(&home, &repo, &bootstrap_path, NOW, &["--dry-run"]);
    assert_eq!(o.status.code(), Some(2));
}
