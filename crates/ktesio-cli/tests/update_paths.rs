//! `ktb update` paths the end-to-end tests in update.rs don't reach: where
//! the cache lives, the daily notice at a terminal, every install method,
//! and each way a release download can fail. Nothing reaches the network:
//! the index and releases are file:// folders, or a stand-in `curl`.

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let d = std::env::temp_dir().join(format!("ktesio-upaths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::fs::create_dir_all(d.join("index/kt/es")).unwrap();
        Sandbox(d)
    }
    fn index(&self, versions: &[&str]) {
        let body: String = versions
            .iter()
            .map(|v| {
                let (v, yanked) = match v.strip_suffix(" yanked") {
                    Some(v) => (v, true),
                    None => (*v, false),
                };
                format!("{{\"name\":\"ktesio-build\",\"vers\":\"{v}\",\"yanked\":{yanked}}}\n")
            })
            .collect();
        std::fs::write(self.0.join("index/kt/es/ktesio-build"), body).unwrap();
    }
    fn cache(&self) -> PathBuf {
        self.0.join("kh/update")
    }
    /// The variables every spawned ktb gets, on a cleared environment.
    fn env(&self, c: &mut Command) {
        c.env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_HOME", self.0.join("kh"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.0.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.0.join("rel").display()),
            );
    }
    fn cmd(&self, dir: &Path, exe: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(exe);
        c.args(args).current_dir(dir);
        self.env(&mut c);
        c.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    /// Run the command `c` makes.
    fn out(c: impl FnOnce() -> Command) -> Output {
        c().output().unwrap()
    }
    fn run(&self, exe: &Path, args: &[&str]) -> Output {
        Sandbox::out(|| self.cmd(&self.0, exe, args))
    }
    fn json_in(&self, dir: &Path, exe: &Path, args: &[&str]) -> Value {
        let o = Sandbox::out(|| self.cmd(dir, exe, args));
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn json(&self, exe: &Path, args: &[&str]) -> Value {
        self.json_in(&self.0, exe, args)
    }
    /// A repo set up for claude by `exe`, with the model off.
    fn repo(&self, exe: &Path) -> PathBuf {
        let repo = self.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        self.json_in(&repo, exe, &["init", "--host", "claude", "--json"]);
        assert!(
            std::fs::read_to_string(repo.join("ktesio.toml"))
                .unwrap()
                .contains("[tiers.claude]")
        );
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

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn install_copy(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let to = dir.join(ktb().file_name().unwrap());
    exe::copy_exe(ktb(), &to);
    to
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn without_ktesio_home_the_cache_goes_to_xdg_cache_home() {
    let s = Sandbox::new("xdg");
    s.index(&["9.9.9"]);
    let mut c = s.cmd(&s.0, &ktb(), &["update", "--dry-run", "--json"]);
    c.env_remove("KTESIO_HOME")
        .env("XDG_CACHE_HOME", s.0.join("xdg"));
    let o = c.output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let cache = std::fs::read_to_string(s.0.join("xdg/ktesio/update")).unwrap();
    assert!(cache.contains("latest 9.9.9"), "{cache}");
    assert!(!s.cache().exists());
}

#[test]
fn without_any_cache_variable_the_cache_is_in_the_user_cache_folder() {
    let s = Sandbox::new("usercache");
    s.index(&["9.9.9"]);
    let mut c = s.cmd(&s.0, &ktb(), &["update", "--dry-run", "--json"]);
    c.env_remove("KTESIO_HOME");
    let o = c.output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let rel = if cfg!(target_os = "macos") {
        "home/Library/Caches/ktesio/update"
    } else {
        "home/.cache/ktesio/update"
    };
    let cache = std::fs::read_to_string(s.0.join(rel)).unwrap();
    assert!(cache.contains("latest 9.9.9"), "{cache}");
}

#[test]
fn with_no_home_update_still_answers_and_caches_nothing() {
    let s = Sandbox::new("nohome");
    s.index(&["9.9.9"]);
    let mut c = s.cmd(&s.0, &ktb(), &["update", "--dry-run", "--json"]);
    c.env_remove("KTESIO_HOME").env_remove("HOME");
    let o = c.output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["latest"], "9.9.9", "{v}");
    assert!(!s.cache().exists());
    assert!(!s.0.join("home/Library").exists() && !s.0.join("home/.cache").exists());
}

#[test]
fn an_unwritable_cache_is_left_alone() {
    let s = Sandbox::new("rocache");
    s.index(&["9.9.9"]);
    // KTESIO_HOME is a file, so the cache folder can't be made.
    std::fs::write(s.0.join("kh"), "not a folder").unwrap();
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["latest"], "9.9.9", "{v}");
    assert_eq!(
        std::fs::read_to_string(s.0.join("kh")).unwrap(),
        "not a folder"
    );
}

#[test]
fn without_curl_update_is_an_environment_error() {
    let s = Sandbox::new("nocurl");
    s.index(&["9.9.9"]);
    std::fs::create_dir_all(s.0.join("empty")).unwrap();
    let mut c = s.cmd(&s.0, &ktb(), &["update", "--dry-run", "--json"]);
    c.env("PATH", s.0.join("empty"));
    let o = c.output().unwrap();
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    assert!(stderr(&o).contains("curl not available"), "{o:?}");
}

#[test]
fn an_index_of_only_prereleases_and_yanked_versions_has_no_version() {
    let s = Sandbox::new("noversion");
    s.index(&["99.0.0-rc.1", "98.0.0 yanked"]);
    let o = s.run(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(o.status.code(), Some(3), "{o:?}");
    assert!(
        stderr(&o).contains("lists no ktesio-build version"),
        "{o:?}"
    );
    assert!(!s.cache().exists());

    // A stable release wins over a newer pre-release and a yanked one.
    s.index(&["0.0.1", "99.0.0-rc.1", "98.0.0 yanked"]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["latest"], "0.0.1", "{v}");
    assert_eq!(v["update"], false, "{v}");
}

#[test]
fn the_background_check_refreshes_the_cache_quietly() {
    let s = Sandbox::new("bg");
    s.index(&["9.9.9"]);
    let o = s.run(&ktb(), &["__update-check"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(o.stdout.is_empty() && o.stderr.is_empty(), "{o:?}");
    let cache = std::fs::read_to_string(s.cache()).unwrap();
    assert!(cache.contains("latest 9.9.9"), "{cache}");

    // An unreachable index still exits 0 and keeps the last answer.
    std::fs::remove_dir_all(s.0.join("index")).unwrap();
    let o = s.run(&ktb(), &["__update-check"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(o.stderr.is_empty(), "{o:?}");
    assert_eq!(std::fs::read_to_string(s.cache()).unwrap(), cache);
}

#[test]
fn no_newer_version_installs_nothing() {
    let s = Sandbox::new("current");
    s.index(&["0.0.1", VERSION]);
    let exe = install_copy(&s.0.join("bin"));
    let v = s.json(&exe, &["update", "--json"]);
    assert_eq!(v["method"], "binary", "{v}");
    assert_eq!(
        (&v["update"], &v["updated"]),
        (&false.into(), &false.into())
    );
    assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(ktb()).unwrap());
    assert!(v.get("repo").is_none(), "{v}");
}

#[test]
fn cargo_home_decides_where_cargo_installs_live() {
    let s = Sandbox::new("cargohome");
    s.index(&["9.9.9"]);
    let exe = install_copy(&s.0.join("cargo/bin"));
    let o = Sandbox::out(|| {
        let mut c = s.cmd(&s.0, &exe, &["update", "--dry-run", "--json"]);
        c.env("CARGO_HOME", s.0.join("cargo"));
        c
    });
    assert!(o.status.success(), "{o:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["method"], "cargo", "{v}");

    // The same binary under $HOME/.cargo/bin is not a cargo install then.
    let v = s.json(&exe, &["update", "--dry-run", "--json"]);
    assert_eq!(v["method"], "binary", "{v}");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn exec(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        exe::write_exe(path, body);
    }

    /// `PATH` with the sandbox's stand-ins first.
    fn fake_path(s: &Sandbox) -> String {
        format!(
            "{}:{}",
            s.0.join("fake").display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    fn sha256(path: &Path) -> String {
        let o = Command::new("sh")
            .arg("-c")
            .arg("sha256sum \"$1\" 2>/dev/null || shasum -a 256 \"$1\"")
            .arg("sh")
            .arg(path)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()[..64].to_string()
    }

    fn target() -> &'static str {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
            ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
            ("macos", "aarch64") => "aarch64-apple-darwin",
            _ => "x86_64-apple-darwin",
        }
    }

    fn archive() -> String {
        format!("ktb-v9.9.9-{}.tar.gz", target())
    }

    /// A fake ktb: `init` runs `init`, anything else prints `version`.
    fn script(init: &str, version: &str) -> String {
        format!("#!/bin/sh\nif [ \"$1\" = init ]; then\n  {init}\n  exit 0\nfi\necho '{version}'\n")
    }

    const INIT_OK: &str = "echo \"$0 $*\" > \"$HOME/init-args\"\n  echo '{\"steps\":[{\"path\":\"a\",\"state\":\"created\"},{\"path\":\"b\",\"state\":\"unchanged\"},{\"path\":\"c\",\"state\":\"skipped\"}]}'";

    enum Sums {
        Good,
        NoLine,
    }

    /// A v9.9.9 release holding `file` (with `mode`) in the archive folder.
    fn release(s: &Sandbox, file: &str, body: &str, mode: u32, sums: Sums) {
        let name = format!("ktb-v9.9.9-{}", target());
        let rel = s.0.join("rel/v9.9.9");
        std::fs::create_dir_all(rel.join(&name)).unwrap();
        let bin = rel.join(&name).join(file);
        std::fs::write(&bin, body).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(mode)).unwrap();
        let st = Command::new("tar")
            .args(["-czf", &archive(), &name])
            .current_dir(&rel)
            .status()
            .unwrap();
        assert!(st.success());
        std::fs::remove_dir_all(rel.join(&name)).unwrap();
        sums_for(s, sums);
    }

    fn sums_for(s: &Sandbox, sums: Sums) {
        let rel = s.0.join("rel/v9.9.9");
        let line = match sums {
            Sums::Good => format!("{}  {}\n", sha256(&rel.join(archive())), archive()),
            Sums::NoLine => String::new(),
        };
        std::fs::write(
            rel.join("SHA256SUMS"),
            format!("{}  other.zip\n{line}", "1".repeat(64)),
        )
        .unwrap();
    }

    fn good_release(s: &Sandbox, init: &str) {
        release(s, "ktb", &script(init, "ktb 9.9.9"), 0o755, Sums::Good);
    }

    /// `ktb update` of a binary install whose download goes wrong: exit 3
    /// with `why`, and the installed ktb and its folder stay as they were.
    fn fails_and_keeps_ktb(s: &Sandbox, why: &str) {
        fails_and_keeps_ktb_with(s, why, |_| {});
    }

    fn fails_and_keeps_ktb_with(s: &Sandbox, why: &str, f: impl Fn(&mut Command)) {
        s.index(&["9.9.9"]);
        let exe = install_copy(&s.0.join("bin"));
        let o = Sandbox::out(|| {
            let mut c = s.cmd(&s.0, &exe, &["update", "--json"]);
            f(&mut c);
            c
        });
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        assert!(stderr(&o).contains(why), "want {why:?}: {}", stderr(&o));
        assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(ktb()).unwrap());
        let left: Vec<_> = std::fs::read_dir(s.0.join("bin")).unwrap().collect();
        assert_eq!(left.len(), 1, "temp files left: {left:?}");
    }

    #[test]
    fn a_missing_release_is_a_failed_download() {
        let s = Sandbox::new("nodownload");
        fails_and_keeps_ktb(&s, &format!("fetch file://{}", s.0.join("rel").display()));
    }

    #[test]
    fn sha256sums_without_the_archive_installs_nothing() {
        let s = Sandbox::new("noline");
        release(
            &s,
            "ktb",
            &script("exit 0", "ktb 9.9.9"),
            0o755,
            Sums::NoLine,
        );
        fails_and_keeps_ktb(&s, &format!("SHA256SUMS has no line for {}", archive()));
    }

    #[test]
    fn an_archive_that_is_not_one_is_not_unpacked() {
        let s = Sandbox::new("garbage");
        let rel = s.0.join("rel/v9.9.9");
        std::fs::create_dir_all(&rel).unwrap();
        std::fs::write(rel.join(archive()), "not a tarball").unwrap();
        sums_for(&s, Sums::Good);
        fails_and_keeps_ktb(&s, &format!("could not unpack {}", archive()));
    }

    #[test]
    fn an_archive_without_ktb_installs_nothing() {
        let s = Sandbox::new("noktb");
        release(&s, "README", "hello\n", 0o644, Sums::Good);
        fails_and_keeps_ktb(&s, &format!("{} has no ktb file", archive()));
    }

    #[test]
    fn a_new_ktb_that_cannot_run_installs_nothing() {
        let s = Sandbox::new("noexec");
        release(&s, "ktb", &script("exit 0", "ktb 9.9.9"), 0o644, Sums::Good);
        fails_and_keeps_ktb(&s, "the new ktb doesn't run");
    }

    #[test]
    fn a_new_ktb_with_the_wrong_version_installs_nothing() {
        let s = Sandbox::new("wrongver");
        release(&s, "ktb", &script("exit 0", "ktb 1.2.3"), 0o755, Sums::Good);
        fails_and_keeps_ktb(
            &s,
            "the new ktb reports \"ktb 1.2.3\", expected \"ktb 9.9.9\"",
        );
    }

    #[test]
    fn without_tar_the_archive_is_not_unpacked() {
        let s = Sandbox::new("notar");
        good_release(&s, "exit 0");
        let curl = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|d| d.join("curl"))
            .find(|p| p.is_file())
            .expect("curl on PATH");
        let only = s.0.join("only-curl");
        std::fs::create_dir_all(&only).unwrap();
        std::os::unix::fs::symlink(curl, only.join("curl")).unwrap();
        fails_and_keeps_ktb_with(&s, "tar: ", |c| {
            c.env("PATH", &only);
        });
    }

    /// Puts a folder's write bit back before the sandbox is removed.
    struct Writable(PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            // Not run: a folder.
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }

    #[test]
    fn a_folder_ktb_cannot_write_to_is_named() {
        let s = Sandbox::new("rodir");
        s.index(&["9.9.9"]);
        good_release(&s, "exit 0");
        let dir = s.0.join("ro");
        let exe = install_copy(&dir);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let _w = Writable(dir.clone());
        if std::fs::write(dir.join("probe"), "").is_ok() {
            // Running as root: permissions don't stop the update, so it
            // goes through instead.
            let _ = std::fs::remove_file(dir.join("probe"));
            let v = s.json(&exe, &["update", "--json"]);
            assert_eq!(v["updated"], true, "{v}");
            return;
        }
        let o = s.run(&exe, &["update", "--json"]);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let err = stderr(&o);
        assert!(err.contains("can't write to"), "{err}");
        assert!(err.contains("install ktb in a folder you own"), "{err}");
        assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(ktb()).unwrap());
    }

    /// The repo refresh reports an `init` that fails silently or prints
    /// something other than its steps; the update itself still counts.
    fn refresh_error(name: &str, init: &str) -> String {
        let s = Sandbox::new(name);
        s.index(&["9.9.9"]);
        good_release(&s, init);
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&ktb());
        let v = s.json_in(&repo, &exe, &["update", "--json"]);
        assert_eq!(v["updated"], true, "{v}");
        v["repo"]["error"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn a_refresh_names_an_init_that_exits_silently() {
        let err = refresh_error("initexit", "exit 1");
        assert!(err.starts_with("`ktb init` exited with"), "{err}");
    }

    #[test]
    fn a_refresh_names_an_init_without_steps() {
        let err = refresh_error("initnosteps", "echo '{}'");
        assert_eq!(err, "`ktb init` printed no steps");
    }

    #[test]
    fn a_refresh_names_an_init_without_json() {
        let err = refresh_error("initnojson", "echo nope");
        assert_eq!(err, "`ktb init` printed no JSON");
    }

    /// With no endpoints set, the index is crates.io's sparse index and the
    /// release comes from the repository's GitHub releases. A stand-in curl
    /// answers, so nothing leaves the machine.
    #[test]
    fn default_endpoints_are_crates_io_and_github_releases() {
        let s = Sandbox::new("defaults");
        exec(
            &s.0.join("fake/curl"),
            "#!/bin/sh\nfor a; do url=$a; done\necho \"$url\" >> \"$HOME/curl-urls\"\ncase \"$url\" in\n  https://index.crates.io/*) echo '{\"name\":\"ktesio-build\",\"vers\":\"9.9.9\",\"yanked\":false}' ;;\n  *) echo 'curl: (22) not found' >&2; exit 22 ;;\nesac\n",
        );
        let exe = install_copy(&s.0.join("bin"));
        let o = Sandbox::out(|| {
            let mut c = s.cmd(&s.0, &exe, &["update", "--json"]);
            c.env_remove("KTESIO_INDEX_ENDPOINT")
                .env_remove("KTESIO_RELEASES_ENDPOINT")
                .env("PATH", fake_path(&s));
            c
        });
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let urls = std::fs::read_to_string(s.0.join("home/curl-urls")).unwrap();
        let mut lines = urls.lines();
        assert_eq!(
            lines.next(),
            Some("https://index.crates.io/kt/es/ktesio-build")
        );
        let want = format!(
            "{}/releases/download/v9.9.9/{}",
            env!("CARGO_PKG_REPOSITORY"),
            archive()
        );
        assert_eq!(lines.next(), Some(want.as_str()), "{urls}");
        assert!(stderr(&o).contains(&want), "{o:?}");
        assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(ktb()).unwrap());
    }

    /// int-6215cs#ac1: each download of an update ends soon after it stalls,
    /// and starts no retry once the time of one try is up.
    #[test]
    fn a_stalled_download_is_given_up() {
        let s = Sandbox::new("stall");
        let dir = s.0.display();
        exec(
            &s.0.join("fake/curl"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> '{dir}/curl-args'\nfor a; do url=$a; done\ncase \"$url\" in\n  */ktesio-build) echo '{{\"vers\":\"9.9.9\",\"yanked\":false}}' ;;\n  *SHA256SUMS) exit 28 ;;\nesac\n"
            ),
        );
        let exe = install_copy(&s.0.join("bin"));
        let o = Sandbox::out(|| {
            let mut c = s.cmd(&s.0, &exe, &["update", "--json"]);
            c.env("PATH", fake_path(&s));
            c
        });
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let log = std::fs::read_to_string(s.0.join("curl-args")).unwrap();
        let calls: Vec<&str> = log.lines().collect();
        assert_eq!(calls.len(), 3, "index, archive, SHA256SUMS: {log}");
        for (call, secs) in calls.iter().zip([20, 600, 60]) {
            let want = format!(
                "--max-time {secs} --retry-max-time {secs} --speed-limit 1024 --speed-time 30"
            );
            assert!(call.contains(&want), "want {want}: {call}");
        }
    }

    const BREW: &str = "#!/bin/sh\necho \"$*\" >> \"$HOME/brew-args\"\ncase \"$1\" in\n  upgrade) exit \"${BREW_EXIT:-0}\" ;;\n  list) echo \"${BREW_SAYS:-ktb 9.9.9}\" ;;\nesac\n";

    fn brew_exe(s: &Sandbox) -> PathBuf {
        install_copy(&s.0.join("Cellar/ktb/0.0.1/bin"))
    }

    fn brew(s: &Sandbox, exe: &Path, dir: &Path, env: &[(&str, &str)]) -> Output {
        Sandbox::out(|| {
            let mut c = s.cmd(dir, exe, &["update", "--json"]);
            c.env("PATH", fake_path(s)).envs(env.iter().copied());
            c
        })
    }

    /// brew upgrades, the linked `<prefix>/bin/ktb` brew leaves behind
    /// answers for the installed version, and it refreshes the repo.
    #[test]
    fn brew_installs_upgrade_with_brew() {
        let s = Sandbox::new("brew");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/brew"), BREW);
        let exe = brew_exe(&s);
        let repo = s.repo(&exe);
        let linked = s.0.join("bin/ktb");
        exec(&linked, &script(INIT_OK, "ktb 9.9.9"));
        let o = brew(&s, &exe, &repo, &[]);
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["method"], "brew", "{v}");
        assert_eq!(v["command"], "brew upgrade ktb", "{v}");
        assert_eq!(v["updated"], true, "{v}");
        assert!(v["repo"].get("error").is_none(), "{v}");
        let args = std::fs::read_to_string(s.0.join("home/brew-args")).unwrap();
        assert_eq!(args, "upgrade ktb\n");
        let init = std::fs::read_to_string(s.0.join("home/init-args")).unwrap();
        assert!(
            init.starts_with(&format!(
                "{} init --host claude",
                linked.canonicalize().unwrap().display()
            )),
            "{init}"
        );
    }

    /// int-c0kkth#ac4: with Homebrew's cleanup off, `brew list --versions`
    /// keeps the old version next to the new one; the upgrade still counts.
    #[test]
    fn brew_that_keeps_old_versions_is_a_success() {
        let s = Sandbox::new("brewold");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/brew"), BREW);
        let exe = brew_exe(&s);
        let o = brew(&s, &exe, &s.0, &[("BREW_SAYS", "ktb 0.0.1 9.9.9")]);
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["updated"], true, "{v}");
        let args = std::fs::read_to_string(s.0.join("home/brew-args")).unwrap();
        assert_eq!(args, "upgrade ktb\nlist --versions ktb\n");
    }

    /// int-c0kkth#ac4: a new keg in the Cellar is not enough when the
    /// linked `ktb` is still the old one (its link step failed).
    #[test]
    fn brew_with_the_old_ktb_still_linked_is_an_error() {
        let s = Sandbox::new("brewlink");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/brew"), BREW);
        let exe = brew_exe(&s);
        exec(&s.0.join("bin/ktb"), &script(INIT_OK, "ktb 0.0.1"));
        let o = brew(&s, &exe, &s.0, &[("BREW_SAYS", "ktb 0.0.1 9.9.9")]);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let err = stderr(&o);
        assert!(err.contains("left \"ktb 0.0.1\", not ktb 9.9.9"), "{err}");
    }

    #[test]
    fn brew_that_fails_or_lags_is_an_error() {
        let s = Sandbox::new("brewbad");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/brew"), BREW);
        let exe = brew_exe(&s);

        let o = brew(&s, &exe, &s.0, &[("BREW_EXIT", "1")]);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        assert!(stderr(&o).contains("`brew upgrade ktb` failed"), "{o:?}");

        let o = brew(&s, &exe, &s.0, &[("BREW_SAYS", "ktb 0.0.1")]);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let err = stderr(&o);
        assert!(err.contains("left \"ktb 0.0.1\", not ktb 9.9.9"), "{err}");
        assert!(err.contains("Homebrew package may lag"), "{err}");

        // No brew on PATH at all.
        let o = Sandbox::out(|| {
            let mut c = s.cmd(&s.0, &exe, &["update", "--json"]);
            let curl_only = s.0.join("curl-only");
            if !curl_only.exists() {
                std::fs::create_dir_all(&curl_only).unwrap();
                let curl = std::env::split_paths(&std::env::var_os("PATH").unwrap())
                    .map(|d| d.join("curl"))
                    .find(|p| p.is_file())
                    .unwrap();
                std::os::unix::fs::symlink(curl, curl_only.join("curl")).unwrap();
            }
            c.env("PATH", curl_only);
            c
        });
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        assert!(stderr(&o).contains("brew: "), "{o:?}");
        assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(ktb()).unwrap());
    }

    /// A stand-in cargo that installs a fake ktb 9.9.9 over `$CARGO_HOME/bin/ktb`
    /// (a new file, as cargo does), unless CARGO_LAGS is set.
    const CARGO: &str = "#!/bin/sh\necho \"$*\" >> \"$HOME/cargo-args\"\n[ -n \"$CARGO_LAGS\" ] && exit 0\nrm -f \"$CARGO_HOME/bin/ktb\"\ncp \"$HOME/new-ktb\" \"$CARGO_HOME/bin/ktb\"\nchmod 755 \"$CARGO_HOME/bin/ktb\"\n";

    fn cargo(s: &Sandbox, exe: &Path, dir: &Path, lags: bool) -> Output {
        Sandbox::out(|| {
            let mut c = s.cmd(dir, exe, &["update", "--json"]);
            c.env("PATH", fake_path(s))
                .env("CARGO_HOME", s.0.join("cargo"));
            if lags {
                c.env("CARGO_LAGS", "1");
            }
            c
        })
    }

    #[test]
    fn cargo_installs_upgrade_with_cargo_and_refresh_with_the_new_ktb() {
        let s = Sandbox::new("cargoup");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/cargo"), CARGO);
        std::fs::write(s.0.join("home/new-ktb"), script(INIT_OK, "ktb 9.9.9")).unwrap();
        let exe = install_copy(&s.0.join("cargo/bin"));
        let repo = s.repo(&exe);
        let o = cargo(&s, &exe, &repo, false);
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["method"], "cargo", "{v}");
        assert_eq!(v["updated"], true, "{v}");
        let args = std::fs::read_to_string(s.0.join("home/cargo-args")).unwrap();
        assert_eq!(args, "install --locked ktesio-build@9.9.9\n");
        let init = std::fs::read_to_string(s.0.join("home/init-args")).unwrap();
        assert!(init.contains(" init --host claude --json"), "{init}");
        let o = s.run(&exe, &["--version"]);
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "ktb 9.9.9");
    }

    #[test]
    fn cargo_that_lags_the_release_is_an_error() {
        let s = Sandbox::new("cargolag");
        s.index(&["9.9.9"]);
        exec(&s.0.join("fake/cargo"), CARGO);
        let exe = install_copy(&s.0.join("cargo/bin"));
        let o = cargo(&s, &exe, &s.0, true);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        let err = stderr(&o);
        assert!(err.contains(&format!("left \"ktb {VERSION}\"")), "{err}");
        assert!(err.contains("crates.io package may lag"), "{err}");
    }

    /// Run `exe args` with stdout and stderr on a terminal, through
    /// `script`, and return what the terminal showed.
    fn tty(s: &Sandbox, dir: &Path, exe: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
        Sandbox::out(|| {
            let mut c = Command::new("script");
            if cfg!(target_os = "macos") {
                c.args(["-q", "/dev/null"]).arg(exe).args(args);
            } else {
                let line: Vec<String> = std::iter::once(exe.display().to_string())
                    .chain(args.iter().map(|a| a.to_string()))
                    .map(|a| format!("'{a}'"))
                    .collect();
                c.args(["-qec", &line.join(" "), "/dev/null"]);
            }
            c.current_dir(dir);
            s.env(&mut c);
            c.envs(env.iter().copied())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            c
        })
        .stdout
        .iter()
        .map(|&b| b as char)
        .collect()
    }

    fn wait_for(p: &Path, want: &str) -> String {
        let mut last = String::new();
        for _ in 0..200 {
            last = std::fs::read_to_string(p).unwrap_or_default();
            if last.contains(want) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        last
    }

    /// At a terminal: one notice a day, and a stale cache is refreshed by a
    /// background check.
    #[test]
    fn a_terminal_hears_of_a_newer_ktb_once_a_day() {
        let s = Sandbox::new("notice");
        s.index(&["9.9.9"]);
        std::fs::create_dir_all(s.0.join("kh")).unwrap();
        std::fs::write(s.cache(), "checked 0\nlatest 99.0.0\nnoted 0\n").unwrap();
        let shown = tty(&s, &s.0, &ktb(), &["--version"], &[]);
        assert!(shown.contains(&format!("ktb {VERSION}")), "{shown}");
        assert!(
            shown.contains(&format!(
                "ktb 99.0.0 is out (you have {VERSION}). Run `ktb update`."
            )),
            "{shown}"
        );
        // The background check asked the index and kept its answer.
        let cache = wait_for(&s.cache(), "latest 9.9.9");
        assert!(cache.contains("latest 9.9.9"), "{cache}");
        let noted: u64 = cache
            .lines()
            .find_map(|l| l.strip_prefix("noted "))
            .unwrap()
            .parse()
            .unwrap();
        assert!(noted + 60 > now(), "{cache}");

        // Told today already: not again.
        let shown = tty(&s, &s.0, &ktb(), &["--version"], &[]);
        assert!(!shown.contains("is out"), "{shown}");
    }

    #[test]
    fn a_fresh_cache_with_nothing_newer_is_not_touched() {
        let s = Sandbox::new("fresh");
        s.index(&["9.9.9"]);
        std::fs::create_dir_all(s.0.join("kh")).unwrap();
        let body = format!("checked {}\nlatest 0.0.1\nnoted 0\n", now());
        std::fs::write(s.cache(), &body).unwrap();
        let shown = tty(&s, &s.0, &ktb(), &["--version"], &[]);
        assert!(shown.contains(&format!("ktb {VERSION}")), "{shown}");
        assert!(!shown.contains("is out"), "{shown}");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(std::fs::read_to_string(s.cache()).unwrap(), body);
    }

    /// A cache stamped in the future (a clock that went back) is stale.
    #[test]
    fn a_cache_from_the_future_is_checked_again() {
        let s = Sandbox::new("future");
        s.index(&["0.0.2"]);
        std::fs::create_dir_all(s.0.join("kh")).unwrap();
        std::fs::write(s.cache(), "checked 99999999999\nlatest 0.0.1\nnoted 0\n").unwrap();
        let shown = tty(&s, &s.0, &ktb(), &["--version"], &[]);
        assert!(!shown.contains("is out"), "{shown}");
        let cache = std::fs::read_to_string(s.cache()).unwrap();
        assert!(!cache.contains("checked 99999999999"), "{cache}");
        // The background check wrote its answer: nothing writes into the
        // sandbox once the test has removed it.
        let cache = wait_for(&s.cache(), "latest 0.0.2");
        assert!(cache.contains("latest 0.0.2"), "{cache}");
    }

    /// CI, a host driving ktb, or KTESIO_NO_UPDATE_CHECK turn the check
    /// off; KTESIO_NO_UPDATE_CHECK=0 doesn't.
    #[test]
    fn the_check_stays_off_for_ci_hosts_and_opt_outs() {
        let s = Sandbox::new("optout");
        s.index(&["9.9.9"]);
        std::fs::create_dir_all(s.0.join("kh")).unwrap();
        let body = "checked 0\nlatest 99.0.0\nnoted 0\n";
        for env in [
            ("CI", "true"),
            ("CLAUDECODE", "1"),
            ("CODEX_THREAD_ID", "t"),
            ("KTESIO_NO_UPDATE_CHECK", "1"),
        ] {
            std::fs::write(s.cache(), body).unwrap();
            let shown = tty(&s, &s.0, &ktb(), &["--version"], &[env]);
            assert!(!shown.contains("is out"), "{env:?}: {shown}");
            assert_eq!(std::fs::read_to_string(s.cache()).unwrap(), body, "{env:?}");
        }
        std::fs::write(s.cache(), body).unwrap();
        let shown = tty(
            &s,
            &s.0,
            &ktb(),
            &["--version"],
            &[("KTESIO_NO_UPDATE_CHECK", "0")],
        );
        assert!(shown.contains("ktb 99.0.0 is out"), "{shown}");
        // Let that run's background check finish before the cache is reset.
        let cache = wait_for(&s.cache(), "latest 9.9.9");
        assert!(cache.contains("latest 9.9.9"), "{cache}");
        // `ktb update` itself never adds the notice.
        std::fs::write(s.cache(), body).unwrap();
        let shown = tty(&s, &s.0, &ktb(), &["update", "--dry-run"], &[]);
        assert!(!shown.contains("Run `ktb update`."), "{shown}");
    }

    /// At a terminal `ktb update` prints a screen, not JSON; with `--init`
    /// it says what it refreshed (int-vg9cj4#ac3).
    #[test]
    fn update_at_a_terminal_says_what_it_would_do_and_did() {
        let s = Sandbox::new("human");
        s.index(&["9.9.9"]);
        good_release(&s, INIT_OK);
        let exe = install_copy(&s.0.join("bin"));
        let repo = s.repo(&exe);
        std::fs::write(repo.join(".ktesio/installed"), "0.0.1 00000000\n").unwrap();

        let shown = tty(&s, &repo, &exe, &["update", "--dry-run", "--init"], &[]);
        assert!(
            shown.contains(&format!(
                "ktb 9.9.9 is out (you have {VERSION}). `ktb update` would run: replace "
            )),
            "{shown}"
        );
        assert!(
            shown.contains("`ktb update --init` would also refresh the skills and agents in"),
            "{shown}"
        );

        let shown = tty(&s, &repo, &exe, &["update", "--init"], &[]);
        assert!(
            shown.contains(&format!("ktb {VERSION} -> 9.9.9 (binary)")),
            "{shown}"
        );
        assert!(
            shown.contains("refreshed 1 installed file(s) in"),
            "{shown}"
        );
        assert!(
            shown.contains("1 user-level file(s) skipped; run `ktb init --yes`"),
            "{shown}"
        );
    }

    #[test]
    fn update_at_a_terminal_with_nothing_newer() {
        let s = Sandbox::new("humanlatest");
        s.index(&[VERSION]);
        let repo = s.repo(&ktb());

        let shown = tty(&s, &repo, &ktb(), &["update", "--dry-run"], &[]);
        assert!(
            shown.contains(&format!("ktb {VERSION} is the latest")),
            "{shown}"
        );
        assert!(!shown.contains("would also refresh"), "{shown}");

        let shown = tty(&s, &repo, &ktb(), &["update"], &[]);
        assert!(shown.contains("are current"), "{shown}");

        // A stale repo under sudo is named, not refreshed.
        std::fs::write(repo.join(".ktesio/installed"), "0.0.1 00000000\n").unwrap();
        let shown = tty(
            &s,
            &repo,
            &ktb(),
            &["update", "--init"],
            &[("SUDO_UID", "501")],
        );
        assert!(
            shown.contains("were not refreshed: ktb is running under sudo"),
            "{shown}"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join(".ktesio/installed")).unwrap(),
            "0.0.1 00000000\n"
        );
    }
}
