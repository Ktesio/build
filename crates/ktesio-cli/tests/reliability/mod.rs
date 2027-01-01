#![allow(dead_code)]
#[cfg(unix)]
#[path = "../support/exe.rs"]
pub mod exe;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

pub struct Repo {
    dir: PathBuf,
}

impl Repo {
    pub fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.name", "Test"]);
        r.git(&["config", "user.email", "test@example.org"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\n");
        r.put("src/x.rs", "pub fn x() {}\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    pub fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    pub fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    pub fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    pub fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ktb"));
        let cmd = cmd.env_clear();
        if self.control().exists() {
            cmd.env("KTESIO_CONTROL_DIR", self.control())
                .env("TEST_KTB", env!("CARGO_BIN_EXE_ktb"));
        }
        let mut c = cmd
            .args(args)
            .current_dir(self.root())
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        c.wait_with_output().unwrap()
    }
    pub fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    pub fn control(&self) -> PathBuf {
        self.dir.join("control")
    }
    pub fn operator(&self, file: &str, body: &str) {
        std::fs::create_dir_all(self.control()).unwrap();
        #[cfg(unix)]
        if file == "runner" {
            exe::write_exe(self.control().join(file), body);
            return;
        }
        std::fs::write(self.control().join(file), body).unwrap();
    }
    #[cfg(unix)]
    pub fn runner(&self) {
        self.operator("runner", include_str!("provider.py"));
    }
    pub fn task(&self) -> String {
        let intent = self.ok(
            &["record", "intent", "--title", "Approved task"],
            "User asked for the edit.",
        );
        let p=self.plan(serde_json::json!({"intent":intent["id"],"tasks":[{"goal":"Fix typo","files":["src/x.rs"],"check":"git status --short"}]}));
        p["tasks"][0]["id"].as_str().unwrap().into()
    }
    pub fn grant(&self, task: &str, action: &str, id: &str) -> Value {
        let v = serde_json::json!({"id":id,"snapshot":self.ok(&["workflow","inspect",task],""),"action":action,"target":"staging","reason":"user requested","expires":4102444800u64,"seconds":12,"tokens":100,"limit":1000,"reserve":200});
        let mut v = v;
        if matches!(action, "merge" | "publish" | "deploy" | "deploy-local") {
            v["readiness"] = serde_json::json!({"revision":v["snapshot"]["head"],"configuration":"fixture","operator":"operator","reviewer":"reviewer","permissions":true,"network":true,"dns":true,"credentials_until":4102444800u64,"first_failure":"stage report","cleanup_authorized":true,"run_s":8,"cleanup_s":2,"expected_usd_micro":500,"cleanup_usd_micro":200,"ceiling_usd_micro":1000});
        }
        self.operator("approval.json", &v.to_string());
        v
    }
    pub fn plan(&self, input: Value) -> Value {
        self.ok(&["plan", "--json"], &input.to_string())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
