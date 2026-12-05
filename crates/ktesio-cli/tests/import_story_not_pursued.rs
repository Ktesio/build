//! End-to-end: a story an epics file marks as not pursued arrives as
//! history, like a dropped document.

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
    /// The id and record file of the item whose source contains `at`.
    fn record(&self, out: &Value, kind: &str, at: &str) -> (String, String) {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == kind && i["source"].as_str().unwrap().contains(at))
            .unwrap_or_else(|| panic!("no {kind} from {at}: {out}"));
        let id = it["id"].as_str().unwrap().to_string();
        let dir = if kind == "intent" {
            "intents"
        } else {
            "decisions"
        };
        let text =
            std::fs::read_to_string(self.root().join(format!(".ktesio/{dir}/{id}.md"))).unwrap();
        (id, text)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PA: &str = "_bmad-output/planning-artifacts";
const IA: &str = "_bmad-output/implementation-artifacts";

const EPICS: &str = "# Shop - Epic Breakdown

## Epic 8: Orders

### Story 8.1: DROPPED Pay later

Pay in a month.

### Story 8.2: Gift cards

A card holds credit.

Resolved as not pursued.

### Story 8.3: Order flow (Cancellation and refunds)

An order can be undone.

### Story 8.4: Migrate users (Deprecated API support)

Users move over.

### Story 8.5: Report leads not pursued by sales

A list of cold leads.

### Story 8.6: ORDER CANCELLED email

A mail goes out.

### Story 8.7: Order status

- Status: Cancelled is shown on the order
- Status: Cancelled by the customer, in red

~~~text
Status: dropped
~~~

#### Legacy API

Status: deprecated

### Story 8.8: Loyalty points [won’t do]

Points per order.

### Story 8.9: Pay by voucher — RETIRED

A code pays.

## Epic 9: Billing

### Story 9.1: Cancel an order

An order can be cancelled before it ships.

### Story 9.2: Remove deprecated flags

The old flags go.

```text
Status: dropped
```

### Story 9.3: Invoices by mail (dropped)

Invoices are posted.

### Story 9.4 — NOT PURSUED (Option A chosen): Pay by card

Cards are taken at checkout.

### Story 9.5: Refunds [superseded by 9.6]

Refunds go back to the card.

### Story 9.6: Pay by link

A link takes the payment.

**Resolution:** not pursued; Option A covers it.

### Story 9.7: Wallets

- Status: DROPPED
- A wallet pays.
";

const TRACKER: &str = "development_status:
  epic-9: in-progress
  9-1-cancel-an-order: done
  9-2-remove-deprecated-flags: backlog
  9-4-pay-by-card: backlog
  epic-8: in-progress
  8-2-gift-cards: done
";

fn supersedes(record: &str) -> Vec<String> {
    record
        .lines()
        .find(|l| l.starts_with("supersedes"))
        .map(|l| {
            l.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// int-4zv8a7: a story section its heading or its own text marks as given
/// up arrives as history; a title that only uses such a word stays live.
#[test]
fn stories_marked_not_pursued_arrive_as_history() {
    let r = Repo::new("import-not-pursued");
    r.put(&format!("{PA}/epics.md"), EPICS);
    r.put(&format!("{IA}/sprint-status.yaml"), TRACKER);
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    let (_, epic) = r.record(&out, "intent", "epics.md@Epic 9:");

    // int-4zv8a7#ac3: a word in the title, or in a fence, is no mark.
    let (s91, t91) = r.record(&out, "intent", "epics.md@Story 9.1");
    assert!(t91.contains("\"status-done\""), "{t91}");
    let (s92, t92) = r.record(&out, "intent", "epics.md@Story 9.2");
    assert!(t92.contains("\"status-open\""), "{t92}");
    for id in [&s91, &s92] {
        assert!(epic.contains(&format!("depends_on:{id}")), "{id}: {epic}");
    }

    // int-4zv8a7#ac3: a status word inside the title, a phrase that only
    // starts with one, a sub-section's line or a fenced line is no mark.
    let (_, epic8) = r.record(&out, "intent", "epics.md@Epic 8:");
    for n in ["8.3", "8.4", "8.5", "8.6", "8.7"] {
        let (s, t) = r.record(&out, "intent", &format!("epics.md@Story {n}"));
        assert!(!t.contains("status-dropped"), "{n}: {t}");
        assert!(epic8.contains(&format!("depends_on:{s}")), "{n}: {epic8}");
        assert!(
            !out.to_string().contains(&format!("dropped/Story {n}")),
            "{n}: {out}"
        );
    }

    // int-4zv8a7#ac1: marked in the heading; int-4zv8a7#ac2: in its own
    // text. Each is tagged dropped, superseded by its history decision,
    // and not waited on by its epic.
    let mut gone = Vec::new();
    for n in [
        "8.1", "8.2", "8.8", "8.9", "9.3", "9.4", "9.5", "9.6", "9.7",
    ] {
        let (s, t) = r.record(&out, "intent", &format!("epics.md@Story {n}"));
        assert!(t.contains("\"status-dropped\""), "{n}: {t}");
        let (h, ht) = r.record(&out, "decision", &format!("epics.md@dropped/Story {n}"));
        assert!(ht.contains("\"history\""), "{n}: {ht}");
        assert!(supersedes(&ht).contains(&s), "{n}: {ht}");
        assert!(!epic.contains(&s) && !epic8.contains(&s), "{n}: {epic}");
        gone.push((s, h));
    }

    // int-4zv8a7#ac4: the heading's mark wins over the tracker's backlog.
    let (_, t94) = r.record(&out, "intent", "epics.md@Story 9.4");
    assert!(t94.contains("Status: NOT PURSUED"), "{t94}");
    assert!(!t94.contains("\"status-open\""), "{t94}");
    // ... and over the tracker's done.
    let (_, t82) = r.record(&out, "intent", "epics.md@Story 8.2");
    assert!(!t82.contains("\"status-done\""), "{t82}");

    // `status` never offers a dropped story as work.
    let st = r.json(&["status", "--json"]).to_string();
    for (s, _) in &gone {
        assert!(!st.contains(s.as_str()), "{s}: {st}");
    }

    // int-4zv8a7#ac4: a second import of the same file finds nothing new.
    let again = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}
