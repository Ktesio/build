//! End-to-end: a code fence closes only on a line of its own character,
//! at least as long (CommonMark), so a backtick line inside a `~~~` block
//! does not hide the rest of the file.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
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
    /// The record file of the intent whose source contains `at`.
    fn intent(&self, out: &Value, at: &str) -> String {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == "intent" && i["source"].as_str().unwrap().contains(at))
            .unwrap_or_else(|| panic!("no intent from {at}: {out}"));
        let id = it["id"].as_str().unwrap();
        std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn checks(body: &str) -> Vec<&str> {
    body.lines()
        .filter(|l| l.starts_with("ac"))
        .filter_map(|l| l.split_once(": ").map(|x| x.1))
        .collect()
}

const EPICS: &str = "# Docs - Epic Breakdown

## Epic 1: Show code

### Story 1.1: Code blocks

A page shows code.

~~~markdown
```rust
# not a heading
Given text in a fence
~~~

**Acceptance Criteria:**

**Given** a reader
**When** they open the page
**Then** they see the code

## Epic 2: Search

### Story 2.1: Find rows

````text
```
## Epic 9: Not an epic
````

Rows are found by name.
";

/// A `~~~` block holding an unclosed backtick line, and a four-backtick block holding
/// a three-backtick one, are content: the epics and stories after them
/// are imported, and nothing inside them is a heading or a check.
#[test]
fn a_fence_closes_only_on_its_own_marker() {
    let r = Repo::new("import-tilde-fence");
    r.put("_bmad-output/planning-artifacts/epics.md", EPICS);
    let out = r.json(&["import", "--from", "bmad", "--json"]);

    let s11 = r.intent(&out, "epics.md@Story 1.1");
    assert_eq!(
        checks(&s11),
        ["Given a reader When they open the page Then they see the code (line 17)"],
        "{s11}"
    );
    assert!(s11.contains("A page shows code."), "{s11}");

    r.intent(&out, "epics.md@Epic 2:");
    let s21 = r.intent(&out, "epics.md@Story 2.1");
    assert_eq!(checks(&s21), ["Rows are found by name. (line 30)"], "{s21}");
    assert!(!out.to_string().contains("Epic 9"), "{out}");
}
