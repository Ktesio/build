//! End-to-end: the `on` key of `[[status]]` is read and validated on load.
//! A valid table loads; an unknown event, an undefined target, a move to
//! itself, a move from `done` to a status that isn't `done`, and a cycle
//! are each refused with exit 3 naming the status.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, statuses: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-status-moves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        std::fs::write(
            r.root().join("ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n{statuses}"),
        )
        .unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// int-qn0s8w#ac8: a valid `on` table loads.
#[test]
fn valid_moves_load() {
    let r = Repo::new(
        "ok",
        "[[status]]\nname = \"ready\"\non = { planned = \"in-progress\", committed = \"in-progress\" }\n\
         [[status]]\nname = \"in-progress\"\nactive = true\non = { built = \"review\" }\n\
         [[status]]\nname = \"review\"\nnext = false\n\
         [[status]]\nname = \"shipped\"\ndone = true\n\
         [[status]]\nname = \"review-2\"\non = { slice-closed = \"shipped\", task-stopped = \"in-progress\" }\n",
    );
    let o = r.run(&["status", "--json"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

// int-qn0s8w#ac8: a bad `on` table is refused with exit 3 naming the status.
#[test]
fn bad_moves_are_refused() {
    for (bad, names) in [
        (
            "[[status]]\nname = \"review\"\non = { lunch = \"done\" }\n[[status]]\nname = \"done\"\ndone = true\n",
            "review",
        ),
        (
            "[[status]]\nname = \"review\"\non = { built = \"qa\" }\n",
            "review",
        ),
        (
            "[[status]]\nname = \"review\"\non = { built = \"review\" }\n",
            "review",
        ),
        (
            "[[status]]\nname = \"done\"\ndone = true\non = { built = \"review\" }\n[[status]]\nname = \"review\"\n",
            "done",
        ),
        (
            "[[status]]\nname = \"a\"\non = { built = \"b\" }\n[[status]]\nname = \"b\"\non = { planned = \"a\" }\n",
            "cycle",
        ),
    ] {
        let r = Repo::new("bad", bad);
        let o = r.run(&["status", "--json"]);
        assert_eq!(o.status.code(), Some(3), "{bad}");
        let e = String::from_utf8_lossy(&o.stderr);
        assert!(e.contains("ktesio.toml") && e.contains(names), "{bad}: {e}");
    }
}
