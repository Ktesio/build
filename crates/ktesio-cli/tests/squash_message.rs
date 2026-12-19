//! The default squash takes its body from the pull request.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const TEMPLATE: &str = include_str!("../../../.github/pull_request_template.md");
const GUIDE: &str = include_str!("../../../CONTRIBUTING.md");

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktesio-squash-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let repo = Self(dir);
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["commit", "--allow-empty", "-qm", "base"]);
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.0)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.0.join("no-config"))
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.name=Test",
                "-c",
                "user.email=t@example.com",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn example(&self) -> String {
        let (_, section) = GUIDE.split_once("### Squash merges\n").unwrap();
        let (_, code) = section.split_once("```sh\n").unwrap();
        let (example, _) = code.split_once("\n```").unwrap();
        let format = "%(trailers:only)";
        assert_eq!(
            example,
            format!("git log --format='{format}' origin/main..HEAD")
        );
        self.git(&["log", &format!("--format={format}"), "origin/main..HEAD"])
    }

    fn parsed(&self, message: &str) -> String {
        fs::write(self.0.join("message"), message).unwrap();
        self.git(&["interpret-trailers", "--parse", "message"])
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// int-tpweqd#ac1: a docs task keeps its checks and attribution in one final block.
#[test]
fn task_trailers_follow_the_disclosure_and_checklist() {
    let repo = Repo::new("task");
    // Sample values from the v0.0.36 release, kept out of the guide and template.
    let intent = "int-wjdrnx";
    let trailers = format!(
        "Ktesio-Task: tsk-sc734d\n\
         Ktesio-Slice: slc-qs6xmc\n\
         Ktesio-Intent: {intent}\n\
         Ktesio-Checks: {intent}#ac1, {intent}#ac2\n\
         Assisted-by: Codex (GPT-6)\n"
    );
    repo.git(&[
        "commit",
        "--allow-empty",
        "-qm",
        &format!("docs: update guide\n\n{trailers}"),
    ]);
    let body = TEMPLATE
        .replace("- [ ] Assisted:", "- [x] Assisted:")
        .replace(
            "Tool and model (if any):",
            "Tool and model (if any): Codex (GPT-6)",
        );
    let (_, disclosure) = body.split_once("## AI assistance").unwrap();
    let (ai, checklist) = disclosure.split_once("## Checklist").unwrap();
    assert!(ai.lines().any(|line| line.starts_with("- [x] Assisted:")));
    assert!(ai.contains("Tool and model (if any): Codex (GPT-6)"));
    let (_, last_item) = checklist.rsplit_once("- [ ]").unwrap();
    assert!(last_item.contains("CONTRIBUTING.md#squash-merges"));
    let message = format!(
        "docs: update guide (#1)\n\n{}\n\n{}",
        body.trim_end(),
        repo.example()
    );
    assert_eq!(repo.parsed(&message), trailers);
}

/// int-tpweqd#ac2: a contributor without a task can stop at the checklist.
#[test]
fn no_task_needs_no_trailers() {
    let repo = Repo::new("plain");
    repo.git(&["commit", "--allow-empty", "-qm", "docs: fix typo"]);
    let body = TEMPLATE.replace("- [ ] None", "- [x] None");
    assert!(body.lines().any(|line| line == "- [x] None"));
    assert!(!body.contains("Ktesio-") && !body.contains("tsk-"));
    assert!(
        repo.parsed(&format!("docs: fix typo (#2)\n\n{body}"))
            .is_empty()
    );
    assert!(repo.example().trim().is_empty());
}
