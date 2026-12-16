//! `ktb doctor`'s `on PATH` row says when the `ktb` hosts start is behind
//! the latest release the update check last saw, and when a newer `ktb`
//! later on PATH or in mise's installs loses to it (int-8vgg6s).

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-pathver-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("kh")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    /// A stand-in `ktb` in `dir` that says it is version `v`.
    fn fake(&self, dir: &str, v: &str) -> PathBuf {
        self.script(dir, &format!("echo \"ktb {v}\""))
    }
    /// A `ktb` shell script in `dir` with `body`.
    fn script(&self, dir: &str, body: &str) -> PathBuf {
        let d = self.dir.join(dir);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("ktb");
        exe::write_exe(&p, format!("#!/bin/sh\n{body}\n"));
        d
    }
    /// What the update check last found, as its cache file holds it.
    fn cache(&self, latest: &str) {
        std::fs::write(
            self.dir.join("kh/update"),
            format!("checked 0\nlatest {latest}\nnoted 0\n"),
        )
        .unwrap();
    }
    /// `ktb doctor --json` with `PATH` set to `dirs` then the system's.
    fn doctor(&self, dirs: &[&Path]) -> Value {
        let mut path: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
        path.push("/usr/bin:/bin".into());
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(["doctor", "--json"])
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path.join(":"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_HOME", self.dir.join("kh"))
            .env("MISE_DATA_DIR", self.dir.join("mise"))
            // Nothing may be fetched: these endpoints don't exist.
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.dir.join("no-index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.dir.join("no-rel").display()),
            )
            .stdin(Stdio::null())
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn on_path(v: &Value) -> (String, String, String) {
    let r = v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "on PATH")
        .unwrap_or_else(|| panic!("no on PATH row: {v}"));
    let s = |k: &str| r[k].as_str().unwrap_or_default().to_string();
    (s("state"), s("how"), s("fallback"))
}

/// The folder holding the `ktb` under test.
fn this() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_ktb"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// int-8vgg6s#ac1: a `ktb` on PATH older than the cached latest
/// release is partial, names both versions and says `ktb update`.
#[test]
fn behind_the_latest_release_says_update() {
    let r = Repo::new("behind");
    let old = r.fake("old", "0.0.1");
    r.cache("99.0.0");
    let (state, how, fallback) = on_path(&r.doctor(&[&old]));
    assert_eq!(state, "partial", "{how}");
    assert_eq!(
        how,
        format!(
            "{}, ktb 0.0.1; ktb 99.0.0 is out",
            old.join("ktb").display()
        )
    );
    assert_eq!(fallback, "run `ktb update`");
    // Doctor only reads the cache: the check would have written `checked`.
    let c = std::fs::read_to_string(r.dir.join("kh/update")).unwrap();
    assert!(c.starts_with("checked 0\n"), "{c}");
}

/// int-8vgg6s#ac2: a newer `ktb` later on PATH is named, and the row
/// says which one comes first.
#[test]
fn a_newer_copy_later_on_path_is_named() {
    let r = Repo::new("later");
    let old = r.fake("old", "0.0.1");
    let new = r.fake("new", "99.0.0");
    let (state, how, fallback) = on_path(&r.doctor(&[&old, &new]));
    assert_eq!(state, "partial", "{how}");
    assert_eq!(
        how,
        format!(
            "{}, ktb 0.0.1; it comes first and shadows ktb 99.0.0 at {}",
            old.join("ktb").display(),
            new.join("ktb").display()
        )
    );
    assert_eq!(
        fallback,
        format!(
            "remove {}, or put {} before it on PATH",
            old.join("ktb").display(),
            new.display()
        )
    );
}

/// int-8vgg6s#ac3: a newer version in mise's installs, with no mise
/// version in front, is named with the mise command that would use it.
#[test]
fn a_newer_mise_install_is_named() {
    let r = Repo::new("mise");
    let old = r.fake("old", "0.0.1");
    let tool = r.dir.join("mise/installs/github-ktesio-build");
    r.fake("mise/installs/github-ktesio-build/0.0.5", "0.0.5");
    r.fake("mise/installs/github-ktesio-build/98.1.0", "98.1.0");
    std::fs::write(
        tool.join(".mise.backend.toml"),
        "short = \"github:Ktesio/build\"\nfull = \"github:Ktesio/build\"\n",
    )
    .unwrap();
    r.cache("98.1.0");
    let (state, how, fallback) = on_path(&r.doctor(&[&old]));
    assert_eq!(state, "partial", "{how}");
    assert_eq!(
        how,
        format!(
            "{}, ktb 0.0.1; ktb 98.1.0 is out; it comes first and shadows ktb 98.1.0 at {}",
            old.join("ktb").display(),
            tool.join("98.1.0/ktb").display()
        )
    );
    assert_eq!(
        fallback,
        format!(
            "remove {}, or put mise's shims before it on PATH and run `mise use -g github:Ktesio/build@98.1.0`",
            old.join("ktb").display()
        )
    );

    // A shim first on PATH that runs a version mise doesn't hold has no
    // version set: it runs the next `ktb` on PATH.
    let shims = r.fake("mise/shims", "0.0.1");
    let (state, how, fallback) = on_path(&r.doctor(&[&shims, &old]));
    assert_eq!(state, "partial", "{how}");
    assert!(how.contains("shadows ktb 98.1.0 at "), "{how}");
    assert_eq!(
        fallback,
        "set mise's version: `mise use -g github:Ktesio/build@98.1.0`"
    );
}

/// int-8vgg6s#ac4: the near misses stay `yes`: the latest `ktb` first
/// on PATH with an older copy after it, and a mise shim that runs the
/// version mise is set to, even when mise holds a newer one.
#[test]
fn current_or_pinned_stays_yes() {
    let r = Repo::new("current");
    let old = r.fake("old", "0.0.1");
    r.cache(env!("CARGO_PKG_VERSION"));
    let (state, how, _) = on_path(&r.doctor(&[&this(), &old]));
    assert_eq!(state, "yes", "{how}");
    assert_eq!(
        how,
        format!(
            "{}, ktb {}",
            this().join("ktb").display(),
            env!("CARGO_PKG_VERSION")
        )
    );

    r.fake("mise/installs/github-ktesio-build/0.0.5", "0.0.5");
    r.fake("mise/installs/github-ktesio-build/99.0.0", "99.0.0");
    r.cache("99.0.0");
    // A shim is asked with mise's auto-install off; asked otherwise it
    // would say a version mise doesn't hold.
    let shims = r.script(
        "mise/shims",
        "[ \"$MISE_NOT_FOUND_AUTO_INSTALL\" = 0 ] && echo \"ktb 0.0.5\" || echo \"ktb 0.0.4\"",
    );
    let (state, how, _) = on_path(&r.doctor(&[&shims, &old]));
    assert_eq!(state, "yes", "{how}");
    assert_eq!(
        how,
        format!(
            "{}, ktb 0.0.5; ktb 99.0.0 is out, mise sets this version",
            shims.join("ktb").display()
        )
    );
}

/// int-8vgg6s#ac5: a `ktb` in a relative PATH entry (the folder doctor
/// runs in) is never asked its version, so a repo's own `./ktb` can't run.
#[test]
fn a_relative_path_entry_is_not_asked() {
    let r = Repo::new("relative");
    r.cache(env!("CARGO_PKG_VERSION"));
    let ran = r.dir.join("repo/ran");
    r.script(
        "repo",
        &format!("touch '{}'\necho \"ktb 99.0.0\"", ran.display()),
    );
    let (state, how, _) = on_path(&r.doctor(&[&this(), Path::new(".")]));
    assert_eq!(state, "yes", "{how}");
    assert!(!ran.exists(), "doctor ran ./ktb");
}

/// int-6215cs#ac4: a first `ktb` that can't be started, or that fails
/// without giving a version, is `no` with the reason, and doctor fails:
/// every host that starts `ktb mcp` runs into the same.
#[test]
fn a_ktb_that_cannot_run_is_no() {
    let r = Repo::new("broken");
    let fine = r.fake("fine", "0.0.1");
    // Not a program, though some systems hand such a file to a shell.
    let garbage = r.dir.join("garbage");
    std::fs::create_dir_all(&garbage).unwrap();
    exe::write_exe(garbage.join("ktb"), b"\x7fELF\x02garbage\x00\xff");
    // A `#!` line that names nothing fails to start on every unix.
    let lost = r.dir.join("lost");
    std::fs::create_dir_all(&lost).unwrap();
    exe::write_exe(lost.join("ktb"), "#!/nonexistent/interpreter\n");
    let failing = r.script("failing", "echo 'GLIBC_2.99 not found' >&2\nexit 1");
    for dir in [&garbage, &lost, &failing] {
        let v = r.doctor(&[dir, &fine]);
        let (state, how, fallback) = on_path(&v);
        let at = dir.join("ktb").display().to_string();
        assert_eq!(state, "no", "{how}");
        assert!(how.starts_with(&format!("{at} ")), "{how}");
        assert!(how.len() > at.len() + 10, "no reason: {how}");
        assert!(fallback.contains("reinstall"), "{fallback}");
        assert_eq!(v["ok"], false, "{v}");
    }
}

/// int-6215cs#ac5: no answer that leaves room for doubt is called broken: a
/// `ktb` that prints something else, and a mise shim asked with auto-install
/// off, which fails while mise would install the pinned version for a host.
#[test]
fn a_ktb_that_answers_oddly_is_not_called_broken() {
    let r = Repo::new("odd");
    let other = r.script("other", "echo hello");
    let shims = r.script("mise/shims", "exit 1");
    for dir in [&other, &shims] {
        let (state, how, _) = on_path(&r.doctor(&[dir]));
        assert_eq!(state, "yes", "{how}");
        assert_eq!(how, dir.join("ktb").display().to_string());
    }
}

/// int-6215cs#ac5: while another process still writes the file (an install
/// under way), Linux refuses to start it; doctor tries again.
#[cfg(target_os = "linux")]
#[test]
fn a_ktb_still_being_written_is_asked_again() {
    let r = Repo::new("busy");
    let dir = r.fake("bin", "0.0.1");
    // A child holds the file open for writing for a moment.
    let mut writer = Command::new("sh")
        .args(["-c", "exec 3>>\"$1\"; echo open; sleep 0.4", "sh"])
        .arg(dir.join("ktb"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut open = [0u8; 5];
    std::io::Read::read_exact(writer.stdout.as_mut().unwrap(), &mut open).unwrap();
    let (_, how, _) = on_path(&r.doctor(&[&dir]));
    writer.wait().unwrap();
    assert_eq!(how, format!("{}, ktb 0.0.1", dir.join("ktb").display()));
}
