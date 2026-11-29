//! End-to-end: cleanup takes OpenCode's BMAD commands and a `_bmad/custom/`
//! that holds only BMAD's comments, and `references` marks comments.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(
            "_bmad-output/planning-artifacts/prd.md",
            "# PRD: Shop\n\n## Functional Requirements\n\n- A cart holds items.\n",
        );
        r.put("_bmad/core/tasks/help.md", "BMAD's help.\n");
        r.put(
            ".opencode/commands/bmad-help.md",
            "---\ndescription: Help\n---\n\n@skills/bmad-help\n",
        );
        r.put(".opencode/commands/deploy.md", "Deploy the shop.\n");
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }
    fn json(&self, args: &[&str]) -> Value {
        // `references` asks git which tracked files mention a path.
        self.git(&["add", "-A"]);
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// BMAD's stock `_bmad/custom/config.toml`: comments only.
const STOCK: &str = "# Team overrides for _bmad/config.toml.\n#\n# [agents.bmad-agent-pm]\n# description = \"Short PRDs.\"\n";

/// int-p5n54e: OpenCode's BMAD commands and a comments-only `custom/` are
/// scaffolding; a mention in a comment is marked as one.
#[test]
fn cleanup_takes_opencode_commands_and_a_stock_custom_folder() {
    let r = Repo::new("import-cleanup-leftovers");
    r.put("_bmad/custom/config.toml", STOCK);
    r.put("_bmad/custom/.gitignore", "*.user.toml\n");
    r.put("_bmad/custom/agents/pm.toml", STOCK);
    r.put(
        ".gitignore",
        "# BMAD lives in _bmad/core/ until the move.\nnode_modules/\n",
    );
    r.put(
        "scripts/help.sh",
        "# Print BMAD's help.\ncat _bmad/core/tasks/help.md\n",
    );
    // An ignore rule is a real use; a Markdown note is a comment.
    r.put(".dockerignore", "**/_bmad/core/\n");
    r.put(
        "README.md",
        "# Shop\n\n<!-- _bmad/core/ goes with the move -->\n",
    );

    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--cleanup",
        "--dry-run",
        "--json",
    ]);
    // int-p5n54e#ac1: OpenCode's BMAD commands, not the repo's own.
    let sc = dry["scaffolding"].as_array().unwrap();
    assert!(
        sc.contains(&json!(".opencode/commands/bmad-help.md")),
        "{dry}"
    );
    assert!(
        !sc.contains(&json!(".opencode/commands/deploy.md")),
        "{dry}"
    );
    // int-p5n54e#ac2: a custom/ with only comments is not kept, so all of
    // _bmad goes.
    assert!(sc.contains(&json!("_bmad")), "{dry}");
    assert!(dry.get("kept").is_none(), "{dry}");
    // int-p5n54e#ac3: the .gitignore names it only in a comment.
    let m = dry["references"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "_bmad")
        .unwrap_or_else(|| panic!("{dry}"));
    assert_eq!(
        m["files"],
        json!([
            ".dockerignore",
            "scripts/help.sh",
            ".gitignore",
            "README.md"
        ]),
        "{dry}"
    );
    assert_eq!(m["comments"], json!([".gitignore", "README.md"]), "{dry}");

    let out = r.json(&["import", "--from", "bmad", "--cleanup", "--json"]);
    assert_eq!(out["removed"], true, "{out}");
    assert!(!r.root().join("_bmad").exists());
    assert!(!r.root().join(".opencode/commands/bmad-help.md").exists());
    assert!(r.root().join(".opencode/commands/deploy.md").exists());
}

/// int-p5n54e#ac2: a custom/ with a real override is still kept.
#[test]
fn cleanup_keeps_a_custom_folder_with_an_override() {
    let r = Repo::new("import-cleanup-custom");
    r.put(
        "_bmad/custom/config.toml",
        &format!("{STOCK}\n[agents.bmad-agent-pm]\ndescription = \"Short PRDs.\"\n"),
    );
    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--cleanup",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(dry["kept"], json!(["_bmad/custom"]), "{dry}");
    assert!(
        dry["scaffolding"]
            .as_array()
            .unwrap()
            .contains(&json!("_bmad/core")),
        "{dry}"
    );
}

/// int-p5n54e#ac2: a link in custom/ is the person's: it is kept, and a
/// link back to the folder does not loop.
#[cfg(unix)]
#[test]
fn cleanup_keeps_a_custom_folder_with_a_link() {
    let r = Repo::new("import-cleanup-link");
    r.put("_bmad/custom/config.toml", STOCK);
    std::os::unix::fs::symlink(".", r.root().join("_bmad/custom/self")).unwrap();
    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--cleanup",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(dry["kept"], json!(["_bmad/custom"]), "{dry}");
}
