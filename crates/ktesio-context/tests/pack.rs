//! Context packs through the public API: a small repo in a temp folder,
//! synced into a real store, then packed for each kind of task input.

use std::fs;
use std::path::{Path, PathBuf};

use ktesio_context::{PackArgs, PackOut, index_summary, pack, recall_text, search_records};
use ktesio_model::{Config, Repo};
use ktesio_store::Store;

/// A repo folder with `ktesio.toml`, removed on drop. The store is opened
/// last and dropped first, so the folder is free when it goes.
struct Ctx {
    store: Store,
    cfg: Config,
    repo: Repo,
    dir: PathBuf,
}

impl Drop for Ctx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Removes a folder a test made by hand when the test ends, failing or not.
struct Rm(PathBuf);

impl Drop for Rm {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// A record file: `meta` is extra TOML front matter lines.
fn rec(root: &Path, id: &str, kind: &str, title: &str, meta: &str, body: &str) {
    let dir = match kind {
        "intent" => "intents",
        "decision" => "decisions",
        "lesson" => "lessons",
        "control" => "controls",
        k => panic!("kind {k}"),
    };
    put(
        root,
        &format!(".ktesio/{dir}/{id}.md"),
        &format!(
            "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{title}\"\n{meta}+++\n\n{body}\n"
        ),
    );
}

impl Ctx {
    fn empty(name: &str, config: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("ktesio-ctx-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let toml = if config.contains("[index]") {
            config.to_string()
        } else {
            format!("{config}\n[index]\nmodel = \"off\"\n")
        };
        fs::write(dir.join("ktesio.toml"), toml).unwrap();
        let cfg = Config::load(&dir).unwrap();
        let store = Store::open(&dir).unwrap();
        Ctx {
            store,
            cfg,
            repo: Repo::new(&dir),
            dir,
        }
    }

    /// Three modules in a chain (page uses view uses ledger), a module with
    /// many symbols, a search target, and records of every section kind.
    fn full(name: &str, config: &str) -> Ctx {
        let c = Ctx::empty(name, config);
        let r = &c.dir;
        put(
            r,
            "src/ledger.rs",
            "//! Ledger totals.\n\n/// Sum of the ledger.\npub fn compute_ledger_total(x: i64) -> i64 {\n    x\n}\n\nfn ledger_inner_helper() {}\n",
        );
        put(
            r,
            "src/view.rs",
            "pub fn render_ledger_view() -> i64 {\n    crate::ledger::compute_ledger_total(1) + crate::ledger::compute_ledger_total(2)\n}\n",
        );
        put(
            r,
            "src/page.rs",
            "pub fn show_ledger_page() -> i64 {\n    crate::view::render_ledger_view()\n}\n",
        );
        put(
            r,
            "src/search.rs",
            "pub fn reconcile_quarterly_statements() {}\n\npub fn unrelated_other_thing() {}\n\nfn private_bits_here() {}\n",
        );
        let mut huge = String::from("//! Many items.\n\n");
        for i in 0..60 {
            if i % 2 == 0 {
                huge.push_str(&format!("/// Item {i}.\n"));
            }
            huge.push_str(&format!("pub fn huge_{}_{i:03}() {{}}\n\n", "é".repeat(8)));
        }
        for i in 0..30 {
            huge.push_str(&format!("fn pv_{}_{i:02}() {{}}\n\n", "é".repeat(8)));
        }
        put(r, "src/huge.rs", &huge);

        rec(
            r,
            "ctl-aaaaaa",
            "control",
            "Keep the build green",
            "check = \"true\"\nseverity = \"warn\"\n",
            "Run the tests before a commit.",
        );
        rec(
            r,
            "les-aaaaaa",
            "lesson",
            "Read before writing",
            "",
            "Look at the module first.",
        );
        let long = "w".repeat(150);
        rec(
            r,
            "dec-aaaaaa",
            "decision",
            "Repo wide rule",
            "",
            &format!("{long}\n\nSecond paragraph."),
        );
        rec(
            r,
            "dec-bbbbbb",
            "decision",
            "Ledger stays integer cents",
            "paths = [\"src/ledger.rs\"]\n",
            "Cents, never floats.",
        );
        rec(
            r,
            "dec-cccccc",
            "decision",
            "Views are pure",
            "paths = [\"other/\"]\nlinks = [\"touches:dec-dddddd\"]\n",
            "",
        );
        rec(
            r,
            "dec-dddddd",
            "decision",
            "Hopped decision",
            "paths = [\"other/\"]\n",
            "Reached by one hop.",
        );
        rec(
            r,
            "int-aaaaaa",
            "intent",
            "Show ledger totals on the view",
            "paths = [\"src/view.rs\"]\nlinks = [\"depends_on:dec-cccccc\"]\n",
            "The view shows the ledger total.",
        );
        rec(
            r,
            "int-bbbbbb",
            "intent",
            "Reconcile quarterly statements",
            "paths = [\"other/\"]\n",
            "Quarterly statements reconcile against the bank.",
        );
        c
    }

    fn pack(&mut self, task: &str, files: &[&str], ids: &[&str], tier: Option<&str>) -> PackOut {
        self.try_pack(task, files, ids, tier).unwrap()
    }

    fn try_pack(
        &mut self,
        task: &str,
        files: &[&str],
        ids: &[&str],
        tier: Option<&str>,
    ) -> ktesio_model::Result<PackOut> {
        pack(
            &self.repo,
            &self.cfg,
            &mut self.store,
            PackArgs {
                task: task.into(),
                files: files.iter().map(|s| s.to_string()).collect(),
                ids: ids.iter().map(|s| s.to_string()).collect(),
                tier: tier.map(str::to_string),
            },
        )
    }
}

/// The text of one `## ` section of a pack, without its heading.
fn section<'a>(pack: &'a str, title: &str) -> &'a str {
    let head = format!("\n## {title}\n");
    let at = pack
        .find(&head)
        .unwrap_or_else(|| panic!("no {title} in\n{pack}"))
        + head.len();
    let rest = &pack[at..];
    &rest[..rest.find("\n## ").unwrap_or(rest.len())]
}

#[test]
fn each_tier_sets_its_budget_and_others_are_refused() {
    let mut c = Ctx::empty("tiers", "");
    assert_eq!(c.pack("a task", &[], &[], Some("fast")).budget, 4_000);
    assert_eq!(c.pack("a task", &[], &[], Some("balanced")).budget, 12_000);
    assert_eq!(c.pack("a task", &[], &[], None).budget, 12_000);
    assert_eq!(c.pack("a task", &[], &[], Some("deep")).budget, 30_000);
    let e = c.try_pack("a task", &[], &[], Some("huge")).unwrap_err();
    assert!(e.to_string().contains("tier \"huge\""), "{e}");
    assert!(e.to_string().contains("fast, balanced or deep"), "{e}");
}

#[test]
fn an_empty_index_still_packs_the_task_text() {
    let mut c = Ctx::empty("empty", "");
    let out = c.pack("Write the first module", &[], &[], Some("fast"));
    assert!(out.pack.starts_with("# Ktesio Build context pack\n"));
    assert_eq!(section(&out.pack, "Task"), "Write the first module\n");
    assert!(out.ids.is_empty() && out.files.is_empty(), "{out:?}");
    assert!(out.estimated && !out.cached);
    assert!(out.tokens > 0 && out.tokens <= out.budget);
    let sum = index_summary(&c.store).unwrap();
    assert_eq!(sum["files"], 0);
    assert_eq!(sum["symbols"], 0);
    // No task, no files, no records: just the header.
    let out = c.pack("", &[], &[], None);
    assert_eq!(out.pack, "# Ktesio Build context pack\n");
}

#[test]
fn a_record_task_walks_its_paths_links_and_neighbours() {
    let mut c = Ctx::full("record", "");
    let out = c.pack("int-aaaaaa", &[], &[], Some("deep"));
    let p = &out.pack;
    // Stable prefix first: controls, lessons, repo-wide decisions.
    let ctl = p.find("## Controls").unwrap();
    let les = p.find("## Lessons").unwrap();
    let dec = p.find("## Repo decisions").unwrap();
    let task = p.find("## Task").unwrap();
    assert!(ctl < les && les < dec && dec < task, "{p}");
    assert!(section(p, "Controls").contains("### ctl-aaaaaa Keep the build green (control)"));
    assert!(section(p, "Lessons").contains("Look at the module first."));
    // A repo-wide decision is one line, its long first line cut at 100 bytes.
    let d = section(p, "Repo decisions");
    assert!(
        d.contains(&format!(
            "- dec-aaaaaa Repo wide rule: {}...\n",
            "w".repeat(100)
        )),
        "{d}"
    );
    assert!(!d.contains("Second paragraph"));
    // The task is the record itself, in full.
    let t = section(p, "Task");
    assert!(t.starts_with(
        "### int-aaaaaa Show ledger totals on the view (intent)\npaths: src/view.rs\n"
    ));
    assert!(t.contains("The view shows the ledger total."));
    // Linked records, and one hop further along their links.
    let r = section(p, "Related records");
    assert!(
        r.contains("### dec-cccccc Views are pure (decision)\npaths: other/\n"),
        "{r}"
    );
    assert!(
        r.contains("### dec-dddddd Hopped decision (decision)"),
        "{r}"
    );
    assert!(
        !r.contains("### int-aaaaaa"),
        "the task is not its own related record"
    );
    assert_eq!(out.ids[..3], ["ctl-aaaaaa", "les-aaaaaa", "dec-aaaaaa"]);
    assert!(out.ids.contains(&"int-aaaaaa".to_string()));
    assert!(out.ids.contains(&"dec-dddddd".to_string()));
    // The record's path is the code in scope; its users and uses neighbour it.
    assert_eq!(out.files[0], "src/view.rs");
    assert!(section(p, "Code in scope").starts_with("### src/view.rs (rust, 3 lines)\n"));
    let n = section(p, "Neighbouring modules");
    assert!(
        n.contains("### src/page.rs (rust, 3 lines) uses the above (1 names)"),
        "{n}"
    );
    assert!(
        n.contains("### src/ledger.rs (rust, 8 lines) used by the above (1 names): Ledger totals."),
        "{n}"
    );
    assert!(n.contains("// Sum of the ledger."), "{n}");
    // The task words match the private helper, so it is listed as a hit.
    assert!(n.contains("fn ledger_inner_helper()\n"), "{n}");
    assert!(out.files.contains(&"src/page.rs".to_string()));
    assert!(out.files.contains(&"src/ledger.rs".to_string()));
}

#[test]
fn an_unknown_record_id_is_a_usage_error() {
    let mut c = Ctx::full("unknown", "");
    let e = c.try_pack("int-zzzzzz", &[], &[], None).unwrap_err();
    assert!(e.to_string().contains("unknown record int-zzzzzz"), "{e}");
}

#[test]
fn ids_and_file_patterns_seed_the_pack() {
    let mut c = Ctx::full("ids", "");
    let out = c.pack(
        "",
        &["./src/ledger.rs"],
        &["dec-bbbbbb", "int-zzzzzz"],
        None,
    );
    assert!(
        !out.pack.contains("## Task"),
        "no task text, no task section"
    );
    assert_eq!(out.files[0], "src/ledger.rs");
    let r = section(&out.pack, "Related records");
    assert!(
        r.contains("### dec-bbbbbb Ledger stays integer cents (decision)"),
        "{r}"
    );
    assert!(r.contains("Cents, never floats."));
    assert!(out.ids.contains(&"dec-bbbbbb".to_string()));
    assert!(
        !out.ids.contains(&"int-zzzzzz".to_string()),
        "unknown ids are skipped"
    );
    // The users of the ledger are its neighbours.
    assert!(section(&out.pack, "Neighbouring modules").contains("### src/view.rs"));
}

#[test]
fn task_text_naming_a_file_and_a_symbol_seeds_both() {
    let mut c = Ctx::full("names", "");
    let out = c.pack(
        "Fix compute_ledger_total in ledger.rs and call reconcile_quarterly_statements",
        &[],
        &[],
        None,
    );
    assert!(
        out.files.contains(&"src/ledger.rs".to_string()),
        "{:?}",
        out.files
    );
    assert!(
        out.files.contains(&"src/search.rs".to_string()),
        "{:?}",
        out.files
    );
    let code = section(&out.pack, "Code in scope");
    assert!(
        code.contains("pub fn compute_ledger_total(x: i64) -> i64"),
        "{code}"
    );
    assert!(
        code.contains("pub fn reconcile_quarterly_statements()"),
        "{code}"
    );
    // The record whose paths cover a seed joins the related records.
    assert!(out.ids.contains(&"dec-bbbbbb".to_string()), "{:?}", out.ids);
}

#[test]
fn search_hits_list_only_the_matching_symbols() {
    let mut c = Ctx::full("hits", "");
    let out = c.pack(
        "reconcile quarterly statements",
        &["src/page.rs"],
        &[],
        None,
    );
    assert_eq!(out.files[0], "src/page.rs");
    let h = section(&out.pack, "Search hits");
    assert!(
        h.starts_with("### src/search.rs (rust, 5 lines) search hit\n"),
        "{h}"
    );
    assert!(h.contains("pub fn reconcile_quarterly_statements()"), "{h}");
    assert!(!h.contains("unrelated_other_thing"), "{h}");
    assert!(!h.contains("private"), "{h}");
    // The record that matches the words is a related record.
    let r = section(&out.pack, "Related records");
    assert!(
        r.contains("### int-bbbbbb Reconcile quarterly statements (intent)"),
        "{r}"
    );
    assert!(out.files.contains(&"src/search.rs".to_string()));
}

#[test]
fn a_huge_module_keeps_hits_and_names_the_rest() {
    let mut c = Ctx::full("huge", "");
    let e8 = "é".repeat(8);
    let hit = format!("huge_{e8}_059");
    let out = c.pack(
        &format!("Tune {hit} please"),
        &["src/huge.rs"],
        &[],
        Some("deep"),
    );
    let code = section(&out.pack, "Code in scope");
    assert!(code.starts_with("### src/huge.rs (rust, "), "{code}");
    // The named symbol is listed although it is undocumented and last, and
    // so are the other search hits (the undocumented items match best).
    assert!(code.contains(&format!("pub fn {hit}()")), "{code}");
    assert!(
        code.contains(&format!("pub fn huge_{e8}_057()\n")),
        "{code}"
    );
    // Then documented items, in order, up to 40 listed in all.
    assert!(
        code.contains(&format!("pub fn huge_{e8}_018()  // Item 18.")),
        "{code}"
    );
    assert!(!code.contains(&format!("pub fn huge_{e8}_020()")), "{code}");
    assert_eq!(code.lines().filter(|l| l.starts_with('L')).count(), 40);
    // The other 20 are only named, cut at 300 bytes on a char boundary.
    let more = code
        .lines()
        .find(|l| l.starts_with("+20 more: "))
        .unwrap_or_else(|| panic!("{code}"));
    assert!(more.starts_with(&format!("+20 more: huge_{e8}_020, huge_{e8}_022")));
    assert!(more.ends_with("...") && more.len() <= 303, "{more}");
    assert!(!more.contains(&format!("huge_{e8}_058")), "{more}");
    // Private items are named on one line, cut the same way.
    let private = code
        .lines()
        .find(|l| l.starts_with("private: "))
        .unwrap_or_else(|| panic!("{code}"));
    assert!(private.starts_with(&format!("private: pv_{e8}_00, pv_{e8}_01")));
    assert!(
        private.ends_with("...") && private.len() <= 312,
        "{private}"
    );
}

#[test]
fn a_tight_budget_keeps_the_short_forms() {
    // Byte 300 of the task's first line falls inside a two-byte char.
    let task = format!("{}é{}", "a".repeat(299), " more words".repeat(300));
    let mut c = Ctx::full("tight", "[budgets]\nfast = 200\n");
    let out = c.pack(&task, &["src/view.rs"], &[], Some("fast"));
    assert_eq!(out.budget, 200);
    assert!(out.tokens <= 200, "{}", out.tokens);
    let t = section(&out.pack, "Task");
    assert_eq!(t, format!("{}...\n", "a".repeat(299)));
    assert!(!out.pack.contains("more words"));
    // A record task that no longer fits in full is cut to its first line.
    let mut c = Ctx::full("tight-rec", "[budgets]\nfast = 50\n");
    let out = c.pack("int-aaaaaa", &[], &[], Some("fast"));
    assert!(out.tokens <= 50, "{}", out.pack);
    assert_eq!(
        section(&out.pack, "Task"),
        "- int-aaaaaa Show ledger totals on the view: The view shows the ledger total.\n"
    );
}

#[test]
fn a_repeated_pack_is_served_from_the_cache_until_a_file_changes() {
    let mut c = Ctx::full("cache", "");
    let first = c.pack("int-aaaaaa", &[], &[], None);
    assert!(!first.cached);
    let again = c.pack("int-aaaaaa", &[], &[], None);
    assert!(again.cached);
    assert_eq!(again.pack, first.pack);
    assert_eq!(again.ids, first.ids);
    // Another tier is another key.
    assert!(!c.pack("int-aaaaaa", &[], &[], Some("fast")).cached);
    put(
        &c.dir,
        "src/view.rs",
        "pub fn render_ledger_view() -> i64 {\n    0\n}\n",
    );
    let after = c.pack("int-aaaaaa", &[], &[], None);
    assert!(!after.cached);
    assert!(after.pack.contains("### src/view.rs (rust, 3 lines)"));
}

/// int-gr9eha#ac1: a sync that fails after its data writes leaves the
/// next pack built fresh, never served stale from the cache. Triggers on
/// `meta` stand in for a crash at the generation bump.
#[test]
fn a_sync_failing_after_its_writes_leaves_no_stale_cached_pack() {
    let mut c = Ctx::full("gen-tx", "");
    c.pack("int-aaaaaa", &[], &[], None);
    assert!(c.pack("int-aaaaaa", &[], &[], None).cached);
    c.store
        .conn
        .execute_batch(
            "CREATE TRIGGER fault_i BEFORE INSERT ON meta WHEN NEW.k='gen'
                 BEGIN SELECT RAISE(ABORT, 'fault'); END;
             CREATE TRIGGER fault_u BEFORE UPDATE ON meta WHEN NEW.k='gen'
                 BEGIN SELECT RAISE(ABORT, 'fault'); END;",
        )
        .unwrap();
    put(
        &c.dir,
        "src/view.rs",
        "pub fn render_ledger_view() -> i64 {\n    0\n}\n",
    );
    assert!(c.try_pack("int-aaaaaa", &[], &[], None).is_err());
    c.store
        .conn
        .execute_batch("DROP TRIGGER fault_i; DROP TRIGGER fault_u;")
        .unwrap();
    let after = c.pack("int-aaaaaa", &[], &[], None);
    assert!(!after.cached, "served the pack cached before the edit");
    assert!(after.pack.contains("### src/view.rs (rust, 3 lines)"));
}

#[test]
fn record_search_finds_active_records_by_text() {
    let mut c = Ctx::full("recall", "");
    // Packing syncs the index.
    c.pack("x", &[], &[], Some("fast"));
    let ids = recall_text(&c.store, None, "reconcile quarterly statements", 5).unwrap();
    assert_eq!(
        ids.first().map(String::as_str),
        Some("int-bbbbbb"),
        "{ids:?}"
    );
    assert!(
        recall_text(&c.store, None, "zebra xylophone", 5)
            .unwrap()
            .is_empty()
    );
    let rids = search_records(&c.store, None, "ledger integer cents", 3).unwrap();
    assert!(!rids.is_empty() && rids.len() <= 3);
    let sum = index_summary(&c.store).unwrap();
    assert_eq!(sum["files"], 5);
    assert!(sum["symbols"] >= 90, "{sum:?}");
    assert!(sum["edges"] >= 2, "{sum:?}");
    assert_eq!(sum["vectors"], 0, "the model is off");
}

#[test]
fn record_search_ranks_a_title_match_over_body_mentions() {
    let mut c = Ctx::empty("title-weight", "");
    let r = c.dir.clone();
    rec(
        &r,
        "dec-aaaaaa",
        "decision",
        "Retry on a busy database",
        "",
        "The store waits on a lock held by another process.",
    );
    rec(
        &r,
        "dec-bbbbbb",
        "decision",
        "Pause handling",
        "",
        "retry, then retry",
    );
    rec(
        &r,
        "dec-cccccc",
        "decision",
        "How records are split",
        "",
        "Parts link.",
    );
    rec(
        &r,
        "dec-dddddd",
        "decision",
        "Index rebuild",
        "",
        "The cache is rebuilt when the schema changes.",
    );
    // Enough other records that the searched words are rare (BM25 gives a
    // word in half the records no weight).
    for (i, t) in [
        "Logging",
        "Colours",
        "Tabs",
        "Exit codes",
        "Paging",
        "Help text",
    ]
    .iter()
    .enumerate()
    {
        rec(
            &r,
            &format!("dec-e{i}e{i}e{i}"),
            "decision",
            t,
            "",
            "Unrelated.",
        );
    }
    c.pack("x", &[], &[], Some("fast"));
    let top = |q: &str| recall_text(&c.store, None, q, 5).unwrap();
    // The body that repeats the word is shorter, so one bag of words
    // would rank it first; the title says what the record is about.
    assert_eq!(top("retry")[0], "dec-aaaaaa", "{:?}", top("retry"));
    // "how" in a title is no topic: the record about the cache comes first.
    let ids = top("how is the cache rebuilt");
    assert_eq!(ids[0], "dec-dddddd", "{ids:?}");
    assert!(!ids.contains(&"dec-cccccc".to_string()), "{ids:?}");
}

/// int-qfs6ja#ac5: a superseded record keeps its place in the full-text
/// list (ranking only live records was measured and not kept), but it is
/// never an answer; the record that replaced it is.
#[test]
fn a_superseded_record_is_never_a_recall_answer() {
    let mut c = Ctx::empty("superseded", "");
    let r = c.dir.clone();
    rec(
        &r,
        "dec-aaaaaa",
        "decision",
        "Flaky checks retry twice",
        "",
        "A flaky check is retried twice before it fails.",
    );
    rec(
        &r,
        "dec-bbbbbb",
        "decision",
        "Flaky checks retry once",
        "supersedes = [\"dec-aaaaaa\"]\n",
        "A flaky check gets one retry.",
    );
    for (i, t) in ["Logging", "Colours", "Tabs", "Exit codes", "Paging"]
        .iter()
        .enumerate()
    {
        rec(
            &r,
            &format!("dec-e{i}e{i}e{i}"),
            "decision",
            t,
            "",
            "Unrelated.",
        );
    }
    c.pack("x", &[], &[], Some("fast"));
    let ids = recall_text(&c.store, None, "how often is a flaky check retried", 5).unwrap();
    assert_eq!(ids, ["dec-bbbbbb"], "{ids:?}");
}

/// The page `ktb recall --text` shows for `limit` and `skip`.
fn recall_page(
    c: &Ctx,
    model: Option<&ktesio_embed::Model>,
    q: &str,
    limit: usize,
    skip: usize,
) -> Vec<String> {
    let (page, fetch) = ktesio_model::search_window(Some(limit), Some(skip));
    recall_text(&c.store, model, q, fetch)
        .unwrap()
        .into_iter()
        .skip(skip)
        .take(page)
        .collect()
}

/// int-qfs6ja#ac5 (recall ranking): a small page is the top of the default
/// one. Four superseded records lead the full-text list; a page of one used
/// to rank only 2 x (1 + 0 + 1) = 4 hits, all of them superseded, and came
/// back empty while the default page found the live record.
#[test]
fn a_small_recall_page_is_the_top_of_the_default_one() {
    let mut c = Ctx::empty("small-page", "");
    let r = c.dir.clone();
    let old = ["dec-aaaaaa", "dec-bbbbbb", "dec-cccccc", "dec-dddddd"];
    for id in old {
        rec(
            &r,
            id,
            "decision",
            "Cache eviction order",
            "",
            "Cache eviction drops the oldest entry; eviction runs on write.",
        );
    }
    rec(
        &r,
        "dec-ffffff",
        "decision",
        "Least recently used first",
        "supersedes = [\"dec-aaaaaa\", \"dec-bbbbbb\", \"dec-cccccc\", \"dec-dddddd\"]\n",
        "Replaces the older eviction rules with one: the entry read longest ago goes.",
    );
    for (i, t) in ["Logging", "Colours", "Tabs", "Exit codes", "Paging", "Help"]
        .iter()
        .enumerate()
    {
        rec(
            &r,
            &format!("dec-e{i}e{i}e{i}"),
            "decision",
            t,
            "",
            "Unrelated.",
        );
    }
    c.pack("x", &[], &[], Some("fast"));
    let q = "cache eviction";
    assert_eq!(recall_page(&c, None, q, 10, 0), ["dec-ffffff"]);
    assert_eq!(recall_page(&c, None, q, 1, 0), ["dec-ffffff"]);
    assert_eq!(recall_page(&c, None, q, 3, 0), ["dec-ffffff"]);
}

/// int-qfs6ja#ac5 (recall ranking): every page of a search cuts the same
/// order, past the fixed ranking depth too, so pages never overlap or skip
/// a match. Two lists that rank the matches in opposite orders: the full
/// text one puts short records first, the vector one (`configs` is one
/// more `config` to the model, no match to full text) long ones. Fusing
/// the two at a depth that grows with the page gave each page its own
/// order.
#[test]
fn recall_pages_cut_one_order() {
    let model = std::env::temp_dir().join(format!("ktesio-ctx-pmodel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&model);
    let _rm = Rm(model.clone());
    tiny_model(&model);
    let mut c = Ctx::empty(
        "pages",
        &format!("[index]\nmodel = {:?}\n", model.display().to_string()),
    );
    let r = c.dir.clone();
    for i in 0..30 {
        rec(
            &r,
            &format!("dec-m{i:05}"),
            "decision",
            &format!("Note {i}"),
            "",
            &format!("config {}money money money", "configs ".repeat(i)),
        );
    }
    for i in 0..40 {
        rec(
            &r,
            &format!("dec-u{i:05}"),
            "decision",
            &format!("Other {i}"),
            "",
            "Unrelated.",
        );
    }
    c.pack("x", &[], &[], Some("fast"));
    let m = ktesio_index::model(&c.store, &c.cfg, ktesio_index::Fetch::No).unwrap();
    let q = "config";
    let all = recall_text(&c.store, Some(&m), q, 1_000).unwrap();
    assert_eq!(all.len(), 30, "{all:?}");
    // The vector list is in the ranking.
    assert_ne!(all, recall_text(&c.store, None, q, 1_000).unwrap());
    let page = |limit, skip| recall_page(&c, Some(&m), q, limit, skip);
    assert_eq!(page(3, 0), all[..3]);
    assert_eq!(page(10, 0), all[..10]);
    assert_eq!(page(10, 10), all[10..20]);
    assert_eq!(page(10, 20), all[20..]);
    assert_eq!(page(4, 25), all[25..29]);
}

/// A tiny WordPiece model folder (the format `ktesio_embed::convert_dir` reads).
fn tiny_model(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let words = [
        "[PAD]", "[UNK]", "parse", "config", "file", "##s", "export", "csv", "money", "pay",
        "##ment", "user", "login", "src", "rs", "fn", "pub",
    ];
    let dim = 8;
    let mut data = Vec::new();
    for i in 0..words.len() {
        for d in 0..dim {
            let v: f32 = if d == i % dim { 1.0 } else { 0.05 * d as f32 };
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    let header = serde_json::json!({
        "embeddings": {"dtype": "F32", "shape": [words.len(), dim], "data_offsets": [0, data.len()]}
    })
    .to_string();
    let mut st = Vec::new();
    st.extend_from_slice(&(header.len() as u64).to_le_bytes());
    st.extend_from_slice(header.as_bytes());
    st.extend_from_slice(&data);
    fs::write(dir.join("model.safetensors"), st).unwrap();
    let vocab: serde_json::Map<String, serde_json::Value> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.to_string(), serde_json::json!(i)))
        .collect();
    let tok = serde_json::json!({
        "normalizer": {"type": "BertNormalizer", "lowercase": true},
        "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##", "vocab": vocab}
    });
    fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
    fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
}

#[test]
fn a_local_model_adds_vector_hits_when_no_file_is_named() {
    let model = std::env::temp_dir().join(format!("ktesio-ctx-model-{}", std::process::id()));
    let _ = fs::remove_dir_all(&model);
    let _rm = Rm(model.clone());
    tiny_model(&model);
    let mut c = Ctx::empty(
        "vectors",
        &format!("[index]\nmodel = {:?}\n", model.display().to_string()),
    );
    for i in 0..10 {
        put(
            &c.dir,
            &format!("src/m{i}.rs"),
            &format!("//! Parse config files.\n\npub fn parse_config_{i}() {{}}\n"),
        );
    }
    put(
        &c.dir,
        "src/money.rs",
        "//! Money payment.\n\npub fn pay_user() {}\n",
    );
    put(
        &c.dir,
        "src/other.rs",
        "//! Parse config file.\n\npub fn qqq_zzz() {}\n",
    );
    rec(
        &c.dir,
        "dec-eeeeee",
        "decision",
        "Parse config files once",
        "paths = [\"lib/\"]\n",
        "Config parsing is done at start.",
    );
    let out = c.pack("parse config files", &[], &[], None);
    assert!(index_summary(&c.store).unwrap()["vectors"] > 0);
    // With no file named, the best hits become the code in scope.
    let code = section(&out.pack, "Code in scope");
    assert!(code.contains("### src/m"), "{code}");
    assert!(
        out.files[..4]
            .iter()
            .all(|f| f.len() == 9 && f.starts_with("src/m")),
        "{:?}",
        out.files
    );
    // A module whose summary matches but whose symbols do not comes in by vector.
    assert!(
        out.files.contains(&"src/other.rs".to_string()),
        "{:?}",
        out.files
    );
    assert!(out.ids.contains(&"dec-eeeeee".to_string()), "{:?}", out.ids);
    assert!(out.pack.contains("## Search hits"), "{}", out.pack);
}
