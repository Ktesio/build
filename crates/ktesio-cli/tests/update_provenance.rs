//! End-to-end offline release provenance enforcement in `ktb update`.
//!
//! Tests valid releases (both `refs/heads/main` and hand-pushed `refs/tags/vX.Y.Z`,
//! via both release sidecar `provenance.jsonl` and GitHub Attestations API fallback)
//! and every failure mode, proving that nothing is extracted, executed, or installed
//! and both the installed binary and repo remain intact when verification fails.

#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;
#[path = "support/provenance.rs"]
mod prov;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("ktesio-uprov-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::fs::create_dir_all(d.join("index/kt/es")).unwrap();
        let s = Self(d);
        prov::write_default_root(&s.root_path());
        s
    }

    fn root_path(&self) -> PathBuf {
        self.0.join("trusted_root.json")
    }

    fn index(&self, versions: &[&str]) {
        let body: String = versions
            .iter()
            .map(|v| format!("{{\"name\":\"ktesio-build\",\"vers\":\"{v}\",\"yanked\":false}}\n"))
            .collect();
        std::fs::write(self.0.join("index/kt/es/ktesio-build"), body).unwrap();
    }

    fn cmd(&self, dir: &Path, exe: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(exe);
        c.args(args)
            .current_dir(dir)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("KTESIO_HOME", self.0.join("kh"))
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.0.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.0.join("rel").display()),
            )
            .env("KTESIO_PROVENANCE_ROOT", self.root_path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }

    fn repo(&self, exe: &Path) -> PathBuf {
        let repo = self.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        let o = self
            .cmd(&repo, exe, &["init", "--host", "claude", "--json"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        repo
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ktb() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ktb"))
}

fn target() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => "x86_64-apple-darwin",
    }
}

fn install_copy(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let to = dir.join("ktb");
    exe::copy_exe(ktb(), &to);
    to
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.ends_with(".ktesio/cache") {
                continue;
            }
            let t = e.file_type().unwrap();
            if t.is_dir() {
                todo.push(p);
            } else if t.is_file() {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Build a v9.9.9 release archive + SHA256SUMS whose binary touches `$HOME/ran`
/// if ever executed. Returns `(rel_dir, archive_name, archive_sha256, sums_bytes)`.
fn build_release(s: &Sandbox, version: &str) -> (PathBuf, String, String, Vec<u8>) {
    let name = format!("ktb-v{version}-{}", target());
    let rel = s.0.join(format!("rel/v{version}"));
    std::fs::create_dir_all(rel.join(&name)).unwrap();
    let bin = rel.join(&name).join("ktb");
    let script = format!(
        "#!/bin/sh\ntouch \"$HOME/ran\"\nif [ \"$1\" = init ]; then\n  echo '{{\"steps\":[]}}'\n  exit 0\nfi\necho 'ktb {version}'\n"
    );
    exe::write_exe(&bin, script);
    let archive = format!("{name}.tar.gz");
    let st = Command::new("tar")
        .args(["-czf", &archive, &name])
        .current_dir(&rel)
        .status()
        .unwrap();
    assert!(st.success());
    std::fs::remove_dir_all(rel.join(&name)).unwrap();
    let archive_sha = prov::hex(&prov::sha256(&std::fs::read(rel.join(&archive)).unwrap()));
    let sums = format!("{}  other.zip\n{archive_sha}  {archive}\n", "1".repeat(64));
    std::fs::write(rel.join("SHA256SUMS"), &sums).unwrap();
    (rel, archive, archive_sha, sums.into_bytes())
}

fn assert_blocked(
    s: &Sandbox,
    exe: &Path,
    repo: &Path,
    before_repo: &BTreeMap<PathBuf, Vec<u8>>,
    o: &Output,
    want: &str,
) {
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains(want), "want {want:?} in stderr: {err}");
    assert!(
        err.contains("installed nothing"),
        "must say nothing was installed: {err}"
    );
    // Installed binary unchanged, temp folders cleaned up, repo intact, downloaded binary NEVER executed.
    assert_eq!(std::fs::read(exe).unwrap(), std::fs::read(ktb()).unwrap());
    assert_eq!(std::fs::read_dir(exe.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(&snapshot(repo), before_repo);
    assert!(
        !s.0.join("home/ran").exists(),
        "unverified binary was executed!"
    );
}

/// int-9fskdp#ac1, int-9fskdp#ac3, int-6215cs#ac12: valid release provenance
/// verifies offline (without `gh` on PATH) for both `refs/heads/main` and a
/// hand-pushed `refs/tags/vX.Y.Z` tag, and via the GitHub Attestations API fallback.
#[test]
fn valid_provenance_installs_without_gh_for_main_tag_and_api_fallback() {
    // 1. Main branch release via provenance.jsonl sidecar (no gh on PATH=/usr/bin:/bin).
    let s = Sandbox::new("main");
    s.index(&["9.9.9"]);
    let (rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
    let auth = prov::TestAuthority::new(1);
    let bundle = auth.sign_bundle(&archive, &archive_sha, &sums, &prov::BundleOpts::default());
    std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
    let exe = install_copy(&s.0.join("bin"));
    let o = s.cmd(&s.0, &exe, &["update", "--json"]).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["updated"], true, "{v}");
    assert!(s.0.join("home/ran").exists());

    // 2. Hand-pushed tag release `refs/tags/v9.9.9`.
    let s = Sandbox::new("tag");
    s.index(&["9.9.9"]);
    let (rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
    let opts = prov::BundleOpts {
        source_ref: "refs/tags/v9.9.9".into(),
        ..Default::default()
    };
    let bundle = auth.sign_bundle(&archive, &archive_sha, &sums, &opts);
    std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
    let exe = install_copy(&s.0.join("bin"));
    let o = s.cmd(&s.0, &exe, &["update", "--json"]).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["updated"], true, "{v}");

    // 3. No provenance.jsonl sidecar -> GitHub Attestations API fallback (`sha256:<hex>`).
    let s = Sandbox::new("api");
    s.index(&["9.9.9"]);
    let (_rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
    let bundle = auth.sign_bundle(&archive, &archive_sha, &sums, &prov::BundleOpts::default());
    let api_dir = s.0.join("api");
    std::fs::create_dir_all(&api_dir).unwrap();
    std::fs::write(
        api_dir.join(format!("sha256:{archive_sha}")),
        format!("{{\"attestations\":[{{\"bundle\":{bundle}}}]}}"),
    )
    .unwrap();
    let exe = install_copy(&s.0.join("bin"));
    let o = s
        .cmd(&s.0, &exe, &["update", "--json"])
        .env(
            "KTESIO_ATTESTATIONS_ENDPOINT",
            format!("file://{}", api_dir.display()),
        )
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["updated"], true, "{v}");
}

/// int-9fskdp#ac2, int-9fskdp#ac3, int-6215cs#ac12: missing, malformed, forged,
/// wrong-repo, wrong-workflow, wrong-ref, substituted-archive+sums, replayed-file,
/// untrusted-CA, or unreadable-root proof all install nothing, never execute the
/// downloaded binary, and leave the installed binary and repo intact.
#[test]
fn invalid_or_missing_provenance_never_executes_or_installs() {
    let auth = prov::TestAuthority::new(1);
    let rogue = prov::TestAuthority::new(2);

    // 1. Missing provenance bundle (no sidecar, no API).
    {
        let s = Sandbox::new("missing");
        s.index(&["9.9.9"]);
        build_release(&s, "9.9.9");
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "unavailable");
    }

    // 2. Malformed bundle JSON.
    {
        let s = Sandbox::new("malformed");
        s.index(&["9.9.9"]);
        let (rel, _, _, _) = build_release(&s, "9.9.9");
        std::fs::write(rel.join("provenance.jsonl"), "{broken").unwrap();
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "provenance check failed");
    }

    // 3. Substituted archive + substituted SHA256SUMS (checksum passes, provenance rejects!).
    {
        let s = Sandbox::new("substituted");
        s.index(&["9.9.9"]);
        let (rel, archive, _sha, _sums) = build_release(&s, "9.9.9");
        // Bundle attests a DIFFERENT archive & SHA256SUMS than what was uploaded.
        let fake_sha = "a".repeat(64);
        let fake_sums = format!("{fake_sha}  {archive}\n");
        let bundle = auth.sign_bundle(
            &archive,
            &fake_sha,
            fake_sums.as_bytes(),
            &prov::BundleOpts::default(),
        );
        std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "does not match download");
    }

    // 4. Policy & cryptographic rejection matrix.
    let cases: Vec<(&str, prov::BundleOpts, &str)> = vec![
        (
            "wrong-repo",
            prov::BundleOpts {
                repo: "evil/build".into(),
                ..Default::default()
            },
            "repository",
        ),
        (
            "wrong-workflow",
            prov::BundleOpts {
                workflow: ".github/workflows/ci.yml".into(),
                ..Default::default()
            },
            "workflow",
        ),
        (
            "wrong-ref-branch",
            prov::BundleOpts {
                source_ref: "refs/heads/attacker".into(),
                ..Default::default()
            },
            "source ref",
        ),
        (
            "wrong-ref-tag",
            prov::BundleOpts {
                source_ref: "refs/tags/v9.9.8".into(),
                ..Default::default()
            },
            "source ref",
        ),
        (
            "replayed-file",
            prov::BundleOpts {
                archive_name: Some(format!("ktb-v9.9.8-{}.tar.gz", target())),
                ..Default::default()
            },
            "does not cover",
        ),
        (
            "missing-sums-subject",
            prov::BundleOpts {
                omit_sums: true,
                ..Default::default()
            },
            "SHA256SUMS",
        ),
        (
            "forged-signature",
            prov::BundleOpts {
                corrupt_dsse_sig: true,
                ..Default::default()
            },
            "signature",
        ),
        (
            "forged-checkpoint",
            prov::BundleOpts {
                corrupt_checkpoint: true,
                ..Default::default()
            },
            "checkpoint",
        ),
        (
            "missing-inclusion-proof",
            prov::BundleOpts {
                omit_inclusion_proof: true,
                ..Default::default()
            },
            "inclusion proof",
        ),
    ];

    for (name, opts, want) in cases {
        let s = Sandbox::new(name);
        s.index(&["9.9.9"]);
        let (rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
        let bundle = auth.sign_bundle(&archive, &archive_sha, &sums, &opts);
        std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, want);
    }

    // 5. Untrusted CA / Rekor authority.
    {
        let s = Sandbox::new("rogue-ca");
        s.index(&["9.9.9"]);
        let (rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
        let bundle = rogue.sign_bundle(&archive, &archive_sha, &sums, &prov::BundleOpts::default());
        std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "trusted root");
    }

    // 6. Unreadable / malformed trusted root.
    {
        let s = Sandbox::new("bad-root");
        s.index(&["9.9.9"]);
        let (rel, archive, archive_sha, sums) = build_release(&s, "9.9.9");
        let bundle = auth.sign_bundle(&archive, &archive_sha, &sums, &prov::BundleOpts::default());
        std::fs::write(rel.join("provenance.jsonl"), format!("{bundle}\n")).unwrap();
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        let before = snapshot(&repo);

        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .env("KTESIO_PROVENANCE_ROOT", s.0.join("missing.json"))
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "could not read trusted root");

        std::fs::write(s.root_path(), "{").unwrap();
        let o = s
            .cmd(&repo, &exe, &["update", "--init", "--json"])
            .output()
            .unwrap();
        assert_blocked(&s, &exe, &repo, &before, &o, "invalid trusted root");
    }
}
