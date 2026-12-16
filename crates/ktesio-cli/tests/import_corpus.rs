//! int-15zrzw#ac7
//!
//! What a second import makes of documents people went on editing, as one
//! corpus. Each folder of `import_corpus/` is a case: `tree/`, the documents
//! of one source format as a repo holds them, and `case.json`, the edits
//! made to them since. One runner states what must hold for every case:
//!
//! - an import right after an import writes nothing, and `check` names no
//!   document; so too once a person restated every state, or settled every
//!   record with a decision of their own;
//! - an edit changes what the case says it does (`expect`) and nothing else:
//!   every other record stays under its id, no file is ever edited, no place
//!   in a document has two live records, and one import settles it all;
//! - the dry run says what the import then writes, and `check` names exactly
//!   the documents whose records the import rewrites in place;
//! - a state a person set survives every edit that leaves the document's
//!   word for it alone;
//! - two branches that each import an edit merge into one live record for
//!   each place.
//!
//! An import bug is a row in the case of its format, or a new folder, not a
//! test file of its own (`KTB_CORPUS=bmad-prd` runs the cases so named). `expect` holds one line for each item that is not
//! `same`: its state and title, then `<-` and the titles it supersedes when
//! they are not just its own, and `stale <title>` for a record whose place
//! is gone from a document that is still there. Every case has a row for
//! each of [`KINDS`], or says in `none` why its format can't have one.
//!
//! Three past fixes, each seen to fail here without it:
//!
//! | fix for | caught by |
//! |---|---|
//! | #194 | `states by hand`: a rewrite put the file's word back |
//! | #200 | `merged with`: both branches' records stayed live |
//! | #235 | `settled by hand`: the next import wrote all of it again |

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

/// What happens to a document after its import. A case may have others.
const KINDS: [&str; 8] = [
    "inserted", "reworded", "moved", "renamed", "split", "status", "reused", "removed",
];

/// Where records are, by kind.
const DIRS: [&str; 4] = ["intents", "decisions", "contracts", "questions"];

/// A live or superseded record file, by what the checks here need.
#[derive(Clone, Debug, PartialEq)]
struct Rec {
    kind: String,
    title: String,
    /// `source` without its hash: the place in a document.
    place: String,
    tags: Vec<String>,
    supersedes: Vec<String>,
    text: String,
}

impl Rec {
    fn state(&self) -> Vec<&String> {
        self.tags
            .iter()
            .filter(|t| t.starts_with("status-"))
            .collect()
    }
    fn by_hand(&self) -> bool {
        self.tags.iter().any(|t| t == "state-by-hand")
    }
}

type Recs = BTreeMap<String, Rec>;

/// The records nothing supersedes.
fn live(all: &Recs) -> Recs {
    let gone: BTreeSet<&String> = all.values().flat_map(|r| &r.supersedes).collect();
    all.iter()
        .filter(|(id, _)| !gone.contains(id))
        .map(|(id, r)| (id.clone(), r.clone()))
        .collect()
}

/// A repo in a temp folder, removed when dropped.
struct Repo {
    dir: PathBuf,
    from: String,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let at = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &at);
        } else {
            // Not run: documents and records.
            std::fs::copy(e.path(), at).unwrap();
        }
    }
}

impl Repo {
    fn empty(from: &str) -> Repo {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ktb-corpus-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Repo {
            dir,
            from: from.to_string(),
        }
    }

    fn new(from: &str, tree: &Path) -> Repo {
        let r = Repo::empty(from);
        copy(tree, &r.root());
        std::fs::create_dir_all(r.root().join(".git")).unwrap();
        std::fs::create_dir_all(r.root().join(".ktesio")).unwrap();
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }

    /// Another repo with the same documents and records.
    fn fork(&self) -> Repo {
        let r = Repo::empty(&self.from);
        copy(&self.root(), &r.root());
        r
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }

    /// `ktb args`, with `input` on stdin: its JSON reply.
    fn ktb(&self, args: &[&str], input: &str) -> Value {
        use std::io::Write;
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin)
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
        let o = c.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn import(&self) -> Value {
        self.ktb(&["import", "--from", &self.from], "")
    }

    fn dry(&self) -> Value {
        self.ktb(&["import", "--from", &self.from, "--dry-run"], "")
    }

    /// The documents `check` says no longer match their records.
    fn drift(&self) -> BTreeSet<String> {
        self.ktb(&["check"], "")["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "source-changed")
            .map(|f| {
                let m = f["msg"].as_str().unwrap();
                let (doc, _) = m.split_once(", the document ").expect(m);
                let at = [" matches ", " match "]
                    .iter()
                    .find_map(|w| doc.rsplit_once(w));
                at.expect(m).1.to_string()
            })
            .collect()
    }

    fn records(&self) -> Recs {
        let mut out = Recs::new();
        for d in DIRS {
            let Ok(dir) = std::fs::read_dir(self.root().join(".ktesio").join(d)) else {
                continue;
            };
            for e in dir {
                let p = e.unwrap().path();
                let text = std::fs::read_to_string(&p).unwrap();
                let field = |k: &str| -> Value {
                    text.lines()
                        .take_while(|l| !l.is_empty())
                        .find_map(|l| l.strip_prefix(k)?.strip_prefix(" = "))
                        .map_or(Value::Null, |v| serde_json::from_str(v).unwrap())
                };
                let one = |k: &str| field(k).as_str().unwrap_or("").to_string();
                let list = |k: &str| -> Vec<String> {
                    field(k)
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_str().unwrap().to_string())
                        .collect()
                };
                let source = one("source");
                let r = Rec {
                    kind: one("kind"),
                    title: one("title"),
                    place: source.rsplit_once('#').map_or("", |s| s.0).to_string(),
                    tags: list("tags"),
                    supersedes: list("supersedes"),
                    text: text.clone(),
                };
                out.insert(one("id"), r);
            }
        }
        out
    }

    /// Apply a row of `case.json` to the documents.
    fn edit(&self, e: &Value) {
        let text = |k: &str| e[k].as_str().unwrap().to_string();
        let file = |rel: &str| self.root().join(rel);
        if let Some([from, to]) = e["move"].as_array().map(Vec::as_slice) {
            let to = file(to.as_str().unwrap());
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::rename(file(from.as_str().unwrap()), to).unwrap();
        }
        if let Some(f) = e["delete"].as_str() {
            let p = file(f);
            if p.is_dir() {
                std::fs::remove_dir_all(p).unwrap();
            } else {
                std::fs::remove_file(p).unwrap();
            }
        }
        for (f, t) in e["write"].as_object().into_iter().flatten() {
            let p = file(f);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, t.as_str().unwrap()).unwrap();
        }
        // `swap`: pairs of texts in `file`, each there once.
        if let Some(pairs) = e["swap"].as_array() {
            let p = file(&text("file"));
            let mut t = std::fs::read_to_string(&p).unwrap();
            for pair in pairs {
                let (old, new) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
                assert_eq!(t.matches(old).count(), 1, "{old:?} in {}", p.display());
                t = t.replace(old, new);
            }
            std::fs::write(&p, t).unwrap();
        }
        // `above`: the block that starts at the first text, up to the second
        // (or `END`), goes above the third.
        if let Some([start, end, above]) = e["above"].as_array().map(Vec::as_slice) {
            let p = file(&text("file"));
            let t = std::fs::read_to_string(&p).unwrap() + "\n";
            let at = |v: &Value| match v.as_str().unwrap() {
                "END" => t.len(),
                s => t.find(s).expect("a text of `above`"),
            };
            let (a, b, to) = (at(start), at(end), at(above));
            assert!(to < a && a < b, "`above` moves a block up");
            let t = format!("{}{}{}{}", &t[..to], &t[a..b], &t[to..a], &t[b..]);
            std::fs::write(&p, t.trim_end().to_string() + "\n").unwrap();
        }
    }
}

fn items(v: &Value) -> &Vec<Value> {
    v["items"].as_array().unwrap()
}

fn not_same(v: &Value) -> Vec<String> {
    items(v)
        .iter()
        .filter(|i| i["state"] != "same")
        .map(|i| format!("{} {}", i["state"].as_str().unwrap(), i["title"]))
        .collect()
}

/// Each item's state and title, for a dry run against its import.
fn states(v: &Value) -> Vec<(Value, Value, Value)> {
    let of = |i: &Value| (i["state"].clone(), i["source"].clone(), i["old"].clone());
    items(v).iter().map(of).collect()
}

/// `expect`, as the records show it.
fn outcome(out: &Value, old: &Recs, new: &Recs) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for i in items(out).iter().filter(|i| i["state"] != "same") {
        let r = &new[i["id"].as_str().unwrap()];
        let mut took: Vec<&str> = r
            .supersedes
            .iter()
            .map(|id| old.get(id).or(new.get(id)).unwrap().title.as_str())
            .collect();
        took.sort();
        let plain = match i["state"].as_str() {
            Some("changed") => took == [r.title.as_str()],
            _ => took.is_empty(),
        };
        let from = if plain {
            String::new()
        } else {
            format!(" <- {}", took.join(", "))
        };
        lines.push(format!(
            "{} {}{from}",
            i["state"].as_str().unwrap(),
            r.title
        ));
    }
    for id in out["stale"].as_array().into_iter().flatten() {
        lines.push(format!("stale {}", old[id.as_str().unwrap()].title));
    }
    lines.sort();
    lines
}

/// What is wrong, by case and step.
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, want: T) {
        if got != want {
            self.0
                .push(format!("{what}\n  got  {got:?}\n  want {want:?}"));
        }
    }
}

/// Nothing to import, nothing for `check` to say, one live record a place.
fn settled(w: &mut Wrong, what: &str, r: &Repo) {
    let (none, all) = (Vec::<String>::new(), r.records());
    w.eq(
        &format!("{what}: the next dry run"),
        not_same(&r.dry()),
        none.clone(),
    );
    w.eq(&format!("{what}: check"), r.drift(), BTreeSet::new());
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for rec in live(&all).values().filter(|x| !x.place.is_empty()) {
        *at.entry(rec.place.clone()).or_default() += 1;
    }
    at.retain(|_, n| *n > 1);
    w.eq(
        &format!("{what}: places with two live records"),
        at,
        BTreeMap::new(),
    );
}

/// One row, applied to `base`: what its import writes.
fn edited(w: &mut Wrong, what: &str, base: &Repo, e: &Value) -> Repo {
    let r = base.fork();
    for t in e["by_hand"].as_array().into_iter().flatten() {
        let all = live(&r.records());
        let (id, _) = all
            .iter()
            .find(|(_, x)| t == x.title.as_str())
            .expect("by_hand");
        r.ktb(
            &[
                "record",
                "decision",
                "--title",
                "Settled by hand",
                "--supersedes",
                id,
                "--fresh",
            ],
            "This one is the past.\n",
        );
    }
    r.edit(e);
    let old = r.records();
    let (dry, drift) = (r.dry(), r.drift());
    w.eq(
        &format!("{what}: files after a dry run"),
        r.records(),
        old.clone(),
    );
    let out = r.import();
    let new = r.records();
    w.eq(
        &format!("{what}: dry run and import"),
        states(&dry),
        states(&out),
    );
    let want: Vec<String> = e["expect"]
        .as_array()
        .expect("expect")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    w.eq(what, outcome(&out, &old, &new), want);
    // Records are never edited, and what nothing rewrites keeps its id.
    for (id, o) in &old {
        w.eq(&format!("{what}: {id}"), new.get(id), Some(o));
    }
    // int-15zrzw#ac8: import and drift share one sameness rule, so `check`
    // names exactly the documents whose live records are rewritten in place.
    let was = live(&old);
    let place = |i: &Value| {
        i["source"]
            .as_str()
            .unwrap()
            .rsplit_once('#')
            .unwrap()
            .0
            .to_string()
    };
    let rewritten: BTreeSet<String> = items(&out)
        .iter()
        .filter(|i| i["state"] == "changed")
        .map(|i| (place(i), i["old"].as_str().unwrap()))
        .filter(|(at, id)| was.get(*id).is_some_and(|o| o.place == *at))
        .map(|(at, _)| at.split('@').next().unwrap().to_string())
        .collect();
    w.eq(
        &format!("{what}: check before the import"),
        drift,
        rewritten,
    );
    settled(w, what, &r);
    r
}

/// The same row where a person had set every state: what they set stays,
/// unless the document's own word for it changed (`plain`, the run without).
fn kept(w: &mut Wrong, what: &str, hand: &Repo, plain: &Repo, e: &Value) {
    let r = hand.fork();
    r.edit(e);
    let before = live(&r.records());
    r.import();
    settled(w, what, &r);
    let (all, plain) = (r.records(), plain.records());
    for new in live(&all).values().filter(|x| x.kind == "intent") {
        let Some((id, old)) = new
            .supersedes
            .iter()
            .find_map(|id| before.get_key_value(id))
        else {
            continue;
        };
        // One that had the state already was not restated.
        let restated = !plain.contains_key(id);
        let at = |x: &&Rec| x.place == new.place && x.kind == "intent";
        let Some(p) = live(&plain).into_values().find(|x| at(&x)) else {
            continue;
        };
        // A story's own file that takes over its section's record gives its
        // own word; a document that only moved says nothing new.
        let said = p
            .supersedes
            .iter()
            .filter_map(|id| plain.get(id))
            .find(|x| x.kind == "intent" && x.place.contains('@') == p.place.contains('@'));
        let want = match said {
            Some(s) if s.state() == p.state() && restated => (old.state(), true),
            _ => (p.state(), false),
        };
        w.eq(
            &format!("{what}: the state of {}", new.title),
            (new.state(), new.by_hand()),
            want,
        );
    }
}

/// `b`'s records added to `a`'s, as a merge of their branches does.
fn merged(a: &Repo, b: &Repo) -> Repo {
    let r = a.fork();
    for d in DIRS {
        let from = b.root().join(".ktesio").join(d);
        if from.is_dir() {
            copy(&from, &r.root().join(".ktesio").join(d));
        }
    }
    r
}

fn case(dir: &Path) -> Vec<String> {
    let name = dir.file_name().unwrap().to_str().unwrap();
    let mut w = Wrong::default();
    let text = std::fs::read_to_string(dir.join("case.json")).unwrap();
    let c: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
    let rows = c["edits"].as_array().unwrap();
    for k in KINDS {
        let has = rows.iter().any(|e| e["edit"] == k) || c["none"][k].is_string();
        w.eq(&format!("{name}: a row or a reason for {k}"), has, true);
    }

    let base = Repo::new(c["from"].as_str().unwrap(), &dir.join("tree"));
    let first = base.import();
    let want = c["items"].as_u64().unwrap() as usize;
    w.eq(&format!("{name}: items"), items(&first).len(), want);
    settled(&mut w, name, &base);

    // Every state set by hand.
    let hand = base.fork();
    let adopted = std::fs::read_to_string(base.root().join("ktesio.toml")).unwrap();
    let state = if adopted.contains("[[status]]") {
        "review"
    } else {
        "on-hold"
    };
    for (id, r) in live(&base.records()) {
        if r.kind == "intent" && r.state() != [&format!("status-{state}")] {
            let args = ["record", "intent", "--supersedes", &id, "--state", state];
            hand.ktb(&args, "");
        }
    }
    settled(&mut w, &format!("{name}, every state set by hand"), &hand);

    // Every record settled by one decision written by hand.
    let past = base.fork();
    let ids: Vec<String> = live(&base.records()).into_keys().collect();
    let mut args = vec!["record", "decision", "--title", "All of it is the past"];
    args.extend(["--tag", "history"]);
    args.extend(ids.iter().flat_map(|id| ["--supersedes", id.as_str()]));
    past.ktb(&args, "We start again.\n");
    let before = past.records();
    settled(&mut w, &format!("{name}, settled by hand"), &past);
    past.import();
    w.eq(
        &format!("{name}, settled by hand: records"),
        past.records(),
        before,
    );

    let mut prev: Option<Repo> = None;
    for e in rows {
        let mut what = format!("{name}, {}", e["edit"].as_str().unwrap());
        if let Some(why) = e["why"].as_str() {
            what.push_str(&format!(" ({why})"));
        }
        let r = edited(&mut w, &what, &base, e);
        if e["by_hand"].is_null() {
            kept(&mut w, &format!("{what}, states by hand"), &hand, &r, e);
        }
        // Two branches: each imported another edit, or one the same edit.
        let mut others: Vec<(&str, Repo)> = prev
            .take()
            .map(|p| ("the edit before", p))
            .into_iter()
            .collect();
        if e["edit"] == "reworded" {
            let twin = base.fork();
            twin.edit(e);
            twin.import();
            others.push(("itself", twin));
        }
        for (with, other) in others {
            let m = merged(&r, &other);
            m.import();
            settled(&mut w, &format!("{what}, merged with {with}"), &m);
        }
        prev = Some(r);
    }
    w.0
}

/// int-15zrzw#ac7: a state set by hand follows its document to another
/// folder, and there too a new word in the document wins.
#[test]
fn a_hand_state_moves_with_its_file_until_the_file_says_more() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/import_corpus/bmad-stories/tree");
    let r = Repo::new("bmad", &tree);
    let folder = "_bmad-output/implementation-artifacts";
    let leave = |r: &Repo| {
        let all = live(&r.records()).into_iter();
        all.filter(|(_, x)| x.title == "1.2: Leave")
            .collect::<Vec<_>>()
    };
    r.import();
    let id = leave(&r)[0].0.clone();
    let args = ["record", "intent", "--supersedes", &id, "--state", "review"];
    r.ktb(&args, "");
    let (from, to) = (
        format!("{folder}/1-2-leave.md"),
        format!("{folder}/stories/1-2-leave.md"),
    );
    r.edit(&serde_json::json!({"move": [from, to]}));
    r.import();
    let moved = leave(&r);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!(moved[0].1.place, to);
    assert_eq!(moved[0].1.state(), ["status-review"]);
    assert!(moved[0].1.by_hand());
    let word = ["Status: ready-for-dev", "Status: done"];
    r.edit(&serde_json::json!({"file": to, "swap": [word]}));
    r.import();
    let said = leave(&r);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].1.state(), ["status-done"]);
    assert!(!said[0].1.by_hand());
}

/// int-15zrzw#ac7: swapping two stories that hand-written intents stand for
/// leaves their epic `same` (the `h` part of the epic's digest is sorted).
#[test]
fn hand_matched_stories_keep_their_epic_same_when_reordered() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/import_corpus/bmad-epics/tree");
    let r = Repo::new("bmad", &tree);
    r.ktb(
        &["record", "intent", "--title", "Story 1.1: Join"],
        "A neighbour joins the shed.\n",
    );
    r.ktb(
        &["record", "intent", "--title", "Story 1.2: Leave"],
        "A member leaves the shed.\n",
    );
    let first = r.import();
    assert_eq!(
        first["matched"].as_array().map(Vec::len),
        Some(2),
        "both stories must match hand-written intents: {first}"
    );
    let epic = items(&first)
        .iter()
        .find(|i| i["title"] == "1: Members" && i["state"] == "new")
        .unwrap_or_else(|| panic!("{first}"));
    assert!(
        epic["source"].as_str().unwrap_or("").contains('h'),
        "epic digest must include hand-matched stories: {epic}"
    );
    let mut w = Wrong::default();
    settled(&mut w, "hand-matched before swap", &r);
    assert!(w.0.is_empty(), "{:?}", w.0);

    r.edit(&serde_json::json!({
        "file": "_bmad-output/planning-artifacts/epics.md",
        "above": ["### Story 1.2:", "### Story 1.3:", "### Story 1.1:"]
    }));
    let dry = r.dry();
    assert_eq!(not_same(&dry), Vec::<String>::new(), "{dry}");
    settled(&mut w, "hand-matched after swap", &r);
    assert!(w.0.is_empty(), "{:?}", w.0);
}

/// int-15zrzw#ac7: every case of the corpus, and every invariant above.
#[test]
fn every_case_holds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/import_corpus");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let only = std::env::var("KTB_CORPUS").unwrap_or_default();
    dirs.retain(|d| d.file_name().unwrap().to_str().unwrap().contains(&only));
    assert!(!dirs.is_empty());
    let wrong: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = dirs.iter().map(|d| s.spawn(move || case(d))).collect();
        runs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(
        wrong.is_empty(),
        "{} wrong:\n\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}
