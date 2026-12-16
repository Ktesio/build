//! `ktb doctor`'s estimate of the MCP tool schemas.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-asf52b#ac5: doctor counts the tools as the server sends them,
/// minified, so its figure is the one `budgets.rs` holds under 1,500.
#[test]
fn doctor_counts_the_schemas_the_server_sends() {
    let r = Repo {
        dir: std::env::temp_dir().join(format!("ktesio-schematok-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&r.dir);
    std::fs::create_dir_all(r.dir.join("repo/.git")).unwrap();
    std::fs::create_dir_all(r.dir.join("home")).unwrap();
    std::fs::write(r.dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ktb"))
        .args(["doctor", "--json"])
        .current_dir(r.dir.join("repo"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", r.dir.join("home"))
        .env("KTESIO_HOME", r.dir.join("home/.ktesio"))
        .env("PATH", "/usr/bin:/bin")
        .env("KTESIO_APPS_DIR", r.dir.join("apps"))
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let row = v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "mcp server")
        .expect("an mcp server row");
    let sent = ktesio_model::est_tokens(&ktesio_mcp::tools().to_string());
    assert_eq!(
        row["how"],
        format!("9 tools, schemas ~{sent} tokens (estimated)")
    );
    assert!(sent < 1_500, "{row}");
}
