//! Per-entry binary record cache under `.ktesio/cache/records-<kind>` and
//! the `recall <id>` fast path (int-5npzcx).

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ktesio_model::{Config, RecallArgs, Repo, StatusArgs, recall, status};

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("ktesio-rec-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("repo")).unwrap();
        fs::create_dir_all(dir.join("outside")).unwrap();
        let s = Scratch { dir };
        s.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        s.put(
            ".ktesio/installed",
            &format!("{} 00000000\n", ktesio_model::VERSION),
        );
        s
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }

    #[cfg(unix)]
    fn outside(&self) -> PathBuf {
        self.dir.join("outside")
    }

    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
    }

    fn put_old(&self, rel: &str, text: &str) {
        self.put(rel, text);
        set_mtime(&self.root().join(rel), whole_seconds_ago(120));
    }

    fn seed_records(&self, intents: usize, decisions: usize) {
        for i in 0..intents {
            self.put_old(
                &format!(".ktesio/intents/int-{i:06}.md"),
                &format!(
                    "+++\nid = \"int-{i:06}\"\nkind = \"intent\"\ntitle = \"Intent {i}\"\n\
                     created = \"2026-12-01\"\n+++\n\nGoal {i}.\n\n- ac1: works\n"
                ),
            );
        }
        for i in 0..decisions {
            let link = if intents > 0 {
                format!("links = [\"implements:int-{:06}\"]\n", i % intents)
            } else {
                String::new()
            };
            self.put_old(
                &format!(".ktesio/decisions/dec-{i:06}.md"),
                &format!(
                    "+++\nid = \"dec-{i:06}\"\nkind = \"decision\"\ntitle = \"Decision {i}\"\n\
                     created = \"2026-12-01\"\n{link}+++\n\nReason {i}.\n"
                ),
            );
        }
    }

    fn cfg(&self) -> Config {
        Config::load(&self.root()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let cache = self.root().join(".ktesio/cache");
            if cache.exists() {
                // Not run: a folder.
                let _ = fs::set_permissions(&cache, fs::Permissions::from_mode(0o755));
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn whole_seconds_ago(secs: u64) -> SystemTime {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(now - secs)
}

fn set_mtime(path: &Path, at: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at)
        .unwrap();
}

/// int-5npzcx#ac1: a second `ops::status` in a fresh `Repo` gives `parsed() == 0`,
/// and editing one record gives `parsed() == 1`.
#[test]
fn fresh_repo_status_hits_cache_and_edit_parses_one() {
    let s = Scratch::new("status-edit");
    s.seed_records(4, 12);
    let cfg = s.cfg();

    let first = Repo::new(s.root());
    status(&first, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(first.parsed(), 16);
    assert!(s.root().join(".ktesio/cache/records-intent").is_file());
    assert!(s.root().join(".ktesio/cache/records-decision").is_file());

    // Fresh Repo reuses the binary cache on disk without parsing a file.
    let second = Repo::new(s.root());
    status(&second, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(second.parsed(), 0, "second status in fresh Repo parses 0");

    // Editing one decision re-parses only that one file.
    s.put_old(
        ".ktesio/decisions/dec-000003.md",
        "+++\nid = \"dec-000003\"\nkind = \"decision\"\ntitle = \"Decision 3 edited\"\n\
         created = \"2026-12-01\"\nlinks = [\"implements:int-000003\"]\n+++\n\nNew reason.\n",
    );
    let third = Repo::new(s.root());
    status(&third, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(
        third.parsed(),
        1,
        "editing one record parses only that record"
    );

    let got = recall(
        &third,
        RecallArgs {
            ids: vec!["dec-000003".into()],
            full: true,
            ..RecallArgs::default()
        },
        4000,
    )
    .unwrap();
    assert_eq!(got.records[0].title, "Decision 3 edited");
    assert_eq!(got.records[0].body.as_deref(), Some("New reason."));

    // A fourth fresh Repo now hits the updated cache with 0 parses.
    let fourth = Repo::new(s.root());
    status(&fourth, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(fourth.parsed(), 0);
}

/// int-5npzcx#ac2: a racy mtime (whole-second mtime within the same second as
/// the cache write) forces a fresh read even in a fresh `Repo`.
#[test]
fn racy_mtime_forces_fresh_read() {
    let s = Scratch::new("racy");
    s.seed_records(2, 4);
    let racy_file = s.root().join(".ktesio/decisions/dec-000001.md");
    set_mtime(&racy_file, whole_seconds_ago(0));
    let cfg = s.cfg();

    let first = Repo::new(s.root());
    status(&first, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(first.parsed(), 6);

    // Only the racy decision is re-parsed in a fresh Repo; the 5 settled files hit cache.
    let second = Repo::new(s.root());
    status(&second, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(second.parsed(), 1, "only the racy file is re-parsed");

    // Once its mtime is settled (not racy), a subsequent load warms and then hits cache.
    set_mtime(&racy_file, whole_seconds_ago(120));
    let third = Repo::new(s.root());
    status(&third, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(third.parsed(), 1);
    let fourth = Repo::new(s.root());
    status(&fourth, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(fourth.parsed(), 0, "settled file hits cache");
}

/// int-5npzcx#ac3: changing `.ktesio/installed` or the `ktb` version invalidates
/// and rebuilds the cache.
#[test]
fn stamp_or_version_change_invalidates_and_rebuilds_cache() {
    let s = Scratch::new("invalidate");
    s.seed_records(2, 4);
    let cfg = s.cfg();

    let r1 = Repo::new(s.root());
    status(&r1, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r1.parsed(), 6);

    // Changing `.ktesio/installed` invalidates every kind cache.
    s.put(
        ".ktesio/installed",
        &format!("{} 11111111\n", ktesio_model::VERSION),
    );
    let r2 = Repo::new(s.root());
    status(&r2, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r2.parsed(), 6, "changed .ktesio/installed rebuilds all");

    let r3 = Repo::new(s.root());
    status(&r3, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r3.parsed(), 0, "rebuilt cache is reused");

    // Tampering the cached ktb version (even with a recomputed checksum) invalidates it.
    let dec_cache = s.root().join(".ktesio/cache/records-decision");
    let mut bytes = fs::read(&dec_cache).unwrap();
    let ver = ktesio_model::VERSION.as_bytes();
    let pos = bytes
        .windows(ver.len())
        .position(|w| w == ver)
        .expect("cache header contains ktb::VERSION");
    bytes[pos] = if bytes[pos] == b'9' { b'8' } else { b'9' };
    // Recompute trailing 8-byte xxh3 checksum so only the version differs.
    if bytes.len() > 8 {
        let end = bytes.len() - 8;
        let h = xxhash_rust::xxh3::xxh3_64(&bytes[..end]);
        bytes[end..].copy_from_slice(&h.to_le_bytes());
    }
    fs::write(&dec_cache, &bytes).unwrap();

    let r4 = Repo::new(s.root());
    status(&r4, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r4.parsed(), 4, "version mismatch rebuilds decisions only");

    let r5 = Repo::new(s.root());
    status(&r5, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r5.parsed(), 0);
}

/// int-5npzcx#ac4: corrupt, truncated, oversized, or symlinked cache files fall
/// back cleanly without error, and a read-only cache folder still answers.
#[test]
fn corrupt_truncated_oversized_and_readonly_cache_fall_back_cleanly() {
    let s = Scratch::new("fallback");
    s.seed_records(2, 4);
    let cfg = s.cfg();

    let r1 = Repo::new(s.root());
    status(&r1, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r1.parsed(), 6);

    let dec_cache = s.root().join(".ktesio/cache/records-decision");
    let orig = fs::read(&dec_cache).unwrap();

    // Corrupt bytes.
    let mut bad = orig.clone();
    let mid = bad.len() / 2;
    bad[mid] ^= 0xff;
    fs::write(&dec_cache, &bad).unwrap();
    let r2 = Repo::new(s.root());
    status(&r2, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r2.parsed(), 4, "corrupt cache falls back and rebuilds");

    // Truncated file.
    fs::write(&dec_cache, &orig[..orig.len().min(10)]).unwrap();
    let r3 = Repo::new(s.root());
    status(&r3, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r3.parsed(), 4, "truncated cache falls back and rebuilds");

    // Oversized file (> 64 MiB sparse).
    {
        let f = File::create(&dec_cache).unwrap();
        f.set_len(64 * 1024 * 1024 + 1).unwrap();
    }
    let r4 = Repo::new(s.root());
    status(&r4, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r4.parsed(), 4, "oversized cache falls back and rebuilds");

    let r5 = Repo::new(s.root());
    status(&r5, &cfg, None, StatusArgs::default()).unwrap();
    assert_eq!(r5.parsed(), 0, "rebuilt cache is now valid");

    // Symlinked cache file is refused (neither read nor overwritten).
    #[cfg(unix)]
    {
        let outside = s.outside().join("victim");
        fs::write(&outside, b"keep me").unwrap();
        fs::remove_file(&dec_cache).unwrap();
        std::os::unix::fs::symlink(&outside, &dec_cache).unwrap();

        let r6 = Repo::new(s.root());
        status(&r6, &cfg, None, StatusArgs::default()).unwrap();
        assert_eq!(r6.parsed(), 4, "symlinked cache file is skipped");
        assert_eq!(
            fs::read(&outside).unwrap(),
            b"keep me",
            "symlink target untouched"
        );
        fs::remove_file(&dec_cache).unwrap();
    }

    // Read-only cache directory still answers without error.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let cache_dir = s.root().join(".ktesio/cache");
        // Empty cache dir so writes are attempted.
        for ent in fs::read_dir(&cache_dir).unwrap().flatten() {
            let _ = fs::remove_file(ent.path());
        }
        fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o555)).unwrap();
        // Skip only if running as root (which can write to 0o555).
        if File::create(cache_dir.join("probe")).is_err() {
            let r7 = Repo::new(s.root());
            let out = status(&r7, &cfg, None, StatusArgs::default()).unwrap();
            assert_eq!(out.findings, 0);
            assert_eq!(r7.parsed(), 6);
            let rec = recall(
                &r7,
                RecallArgs {
                    ids: vec!["dec-000001".into()],
                    ..RecallArgs::default()
                },
                4000,
            )
            .unwrap();
            assert_eq!(rec.records.len(), 1);
            assert_eq!(rec.records[0].id, "dec-000001");
        }
        // Not run: a folder.
        fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// int-5npzcx#ac5: `recall <id>` uses the fast path without parsing unchanged
/// records and preserves `superseded`, `followed`, `missing`, and order.
#[test]
fn recall_by_id_fast_path_matches_full_load() {
    let s = Scratch::new("recall-fast");
    s.seed_records(2, 6);
    // Add a superseding intent chain: int-000000 -> int-900001 -> int-900002
    s.put_old(
        ".ktesio/intents/int-900001.md",
        "+++\nid = \"int-900001\"\nkind = \"intent\"\ntitle = \"Intent 0 v2\"\n\
         created = \"2026-12-02\"\nsupersedes = [\"int-000000\"]\n+++\n\nV2.\n- ac1: v2\n",
    );
    s.put_old(
        ".ktesio/intents/int-900002.md",
        "+++\nid = \"int-900002\"\nkind = \"intent\"\ntitle = \"Intent 0 v3\"\n\
         created = \"2026-12-03\"\nsupersedes = [\"int-900001\"]\n+++\n\nV3.\n- ac1: v3\n",
    );
    // Supersede dec-000002 with dec-900001.
    s.put_old(
        ".ktesio/decisions/dec-900001.md",
        "+++\nid = \"dec-900001\"\nkind = \"decision\"\ntitle = \"Decision 2 v2\"\n\
         created = \"2026-12-02\"\nsupersedes = [\"dec-000002\"]\n\
         links = [\"implements:int-000000\"]\n+++\n\nReplaces dec-000002.\n",
    );

    // Warm the cache.
    let warm = Repo::new(s.root());
    status(&warm, &s.cfg(), None, StatusArgs::default()).unwrap();
    assert_eq!(warm.parsed(), 11);

    // Fresh Repo: recall by ids parses 0 files and preserves superseded + followed.
    let fresh = Repo::new(s.root());
    let out = recall(
        &fresh,
        RecallArgs {
            ids: vec![
                "dec-000000".into(),
                "dec-000002".into(),
                "dec-missing".into(),
                "dec-000000".into(),
            ],
            full: true,
            ..RecallArgs::default()
        },
        4000,
    )
    .unwrap();
    assert_eq!(fresh.parsed(), 0, "recall <id> fast path parses 0 records");
    assert_eq!(out.records.len(), 2);
    assert_eq!(out.records[0].id, "dec-000000");
    assert!(!out.records[0].superseded);
    assert_eq!(
        out.records[0].followed,
        vec!["implements:int-000000 -> int-900002"]
    );
    assert_eq!(out.records[1].id, "dec-000002");
    assert!(out.records[1].superseded);
    assert!(out.records[1].followed.is_empty());
    assert_eq!(out.missing, vec!["dec-missing", "dec-000000"]);
}

/// int-fx8wvh#ac3: `recall <id>` uses O(1) direct directory-stamp lookup when
/// warm, still detects an in-place edit to the requested record, and `status`
/// computes open assumption/question counts without decoding decision bodies.
#[test]
fn recall_direct_fast_path_and_lightweight_status() {
    let s = Scratch::new("o1-recall");
    s.seed_records(3, 20);
    s.put_old(
        ".ktesio/assumptions/asm-000001.md",
        "+++\nid = \"asm-000001\"\nkind = \"assumption\"\ntitle = \"Open asm\"\n\
         created = \"2026-12-01\"\nconfidence = 0.9\nleash = 10\n+++\n\nAssume it.\n",
    );
    s.put_old(
        ".ktesio/assumptions/asm-000002.md",
        "+++\nid = \"asm-000002\"\nkind = \"assumption\"\ntitle = \"Settled asm\"\n\
         created = \"2026-12-01\"\nconfidence = 0.9\nleash = 10\n+++\n\nSettled.\n",
    );
    s.put_old(
        ".ktesio/decisions/dec-999999.md",
        "+++\nid = \"dec-999999\"\nkind = \"decision\"\ntitle = \"Accept asm-000002\"\n\
         created = \"2026-12-02\"\nsupersedes = [\"asm-000002\"]\n+++\n\nAccepted.\n",
    );

    let warm = Repo::new(s.root());
    let st1 = status(&warm, &s.cfg(), None, StatusArgs::default()).unwrap();
    assert_eq!(st1.open.assumptions, 1);
    assert_eq!(st1.open.questions, 0);

    // Fresh Repo: lightweight status hits cache with 0 parses and same open counts.
    let fresh = Repo::new(s.root());
    let st2 = status(&fresh, &s.cfg(), None, StatusArgs::default()).unwrap();
    assert_eq!(fresh.parsed(), 0);
    assert_eq!(st2.open.assumptions, 1);

    // Direct O(1) recall of a settled assumption still sees supersession by decision.
    let fresh2 = Repo::new(s.root());
    let out = recall(
        &fresh2,
        RecallArgs {
            ids: vec!["asm-000002".into(), "dec-000005".into()],
            full: true,
            ..RecallArgs::default()
        },
        4000,
    )
    .unwrap();
    assert_eq!(fresh2.parsed(), 0);
    assert_eq!(out.records.len(), 2);
    assert!(out.records[0].superseded);
    assert!(!out.records[1].superseded);

    // In-place edit to the requested decision is immediately detected even without dir mtime change.
    s.put_old(
        ".ktesio/decisions/dec-000005.md",
        "+++\nid = \"dec-000005\"\nkind = \"decision\"\ntitle = \"Decision 5 edited\"\n\
         created = \"2026-12-01\"\nlinks = [\"implements:int-000002\"]\n+++\n\nEdited body.\n",
    );
    let fresh3 = Repo::new(s.root());
    let out3 = recall(
        &fresh3,
        RecallArgs {
            ids: vec!["dec-000005".into()],
            full: true,
            ..RecallArgs::default()
        },
        4000,
    )
    .unwrap();
    assert_eq!(fresh3.parsed(), 1);
    assert_eq!(out3.records[0].title, "Decision 5 edited");
}
