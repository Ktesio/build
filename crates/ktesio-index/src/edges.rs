//! Import-path resolution and two-tier module-edge builder.
//!
//! Explicit imports and module paths resolve intra-repo targets first (weight
//! [`IMPORT_WEIGHT`]). When a file has resolved explicit imports, global
//! identifier matching is suppressed to eliminate spurious edges on common
//! symbol names; identifier matching remains active as a fallback for files
//! with no resolved explicit imports (and within the same package directory
//! for same-dir package languages like Go, Java, C#, Kotlin, and Swift).

use std::collections::{HashMap, HashSet};

/// Minimum weight assigned to an explicitly resolved import edge (so bare
/// module imports with zero matched symbol tokens still form an edge).
pub(crate) const IMPORT_WEIGHT: i64 = 1;
const MAX_SUFFIX_HITS: usize = 8;

/// Precomputed path lookup tables over all indexed files in a repository.
pub(crate) struct PathIndex {
    by_path: HashMap<String, i64>,
    by_stem: HashMap<String, Vec<i64>>,
    by_dir: HashMap<String, Vec<i64>>,
    by_suffix: HashMap<String, Vec<i64>>,
    crate_roots: HashMap<String, String>,
    parent_dir: HashMap<i64, String>,
}

impl PathIndex {
    pub(crate) fn build(files: &[(i64, String, String)]) -> Self {
        let mut by_path = HashMap::with_capacity(files.len());
        let mut by_stem: HashMap<String, Vec<i64>> = HashMap::with_capacity(files.len());
        let mut by_dir: HashMap<String, Vec<i64>> = HashMap::new();
        let mut by_suffix: HashMap<String, Vec<i64>> = HashMap::new();
        let mut crate_roots: HashMap<String, String> = HashMap::new();
        let mut parent_dir = HashMap::with_capacity(files.len());

        for (id, path, lang) in files {
            by_path.insert(path.clone(), *id);
            let dir = parent_of(path).to_string();
            parent_dir.insert(*id, dir.clone());
            if !is_non_code_lang(lang) {
                by_dir.entry(dir.clone()).or_default().push(*id);
            }
            let stem = strip_ext(path);
            by_stem.entry(stem.to_string()).or_default().push(*id);

            // Trailing 1, 2, 3 path segments of stem for namespace/module resolution.
            let segs: Vec<&str> = stem.split('/').collect();
            for take in [2usize, 3] {
                if segs.len() >= take {
                    let key = segs[segs.len() - take..].join("/");
                    let v = by_suffix.entry(key).or_default();
                    if v.len() <= MAX_SUFFIX_HITS {
                        v.push(*id);
                    }
                }
            }
            if let Some(last) = segs.last() {
                let v = by_suffix.entry((*last).to_string()).or_default();
                if v.len() <= MAX_SUFFIX_HITS {
                    v.push(*id);
                }
            }

            // Detect Rust crate roots (`crates/<name>/src/lib.rs` or `src/lib.rs`).
            if path.ends_with("/src/lib.rs") || path == "src/lib.rs" {
                let src_dir = parent_of(path);
                if let Some(crate_dir) = path.strip_suffix("/src/lib.rs") {
                    if let Some(raw) = crate_dir.rsplit('/').next() {
                        crate_roots.insert(raw.replace('-', "_"), src_dir.to_string());
                    }
                }
            }
        }
        // Drop overly ambiguous suffix entries.
        by_suffix.retain(|_, v| v.len() <= MAX_SUFFIX_HITS);

        Self {
            by_path,
            by_stem,
            by_dir,
            by_suffix,
            crate_roots,
            parent_dir,
        }
    }

    pub(crate) fn same_dir(&self, a: i64, b: i64) -> bool {
        self.parent_dir
            .get(&a)
            .zip(self.parent_dir.get(&b))
            .is_some_and(|(da, db)| da == db)
    }

    fn resolve_target(&self, rel: &str, out: &mut HashSet<i64>) {
        let norm = normalize_rel(rel);
        if norm.is_empty() {
            return;
        }
        if let Some(&id) = self.by_path.get(&norm) {
            out.insert(id);
            return;
        }
        if let Some(ids) = self.by_stem.get(&norm) {
            out.extend(ids.iter().copied());
            return;
        }
        for idx_file in ["index", "mod", "__init__", "lib"] {
            let probe = format!("{norm}/{idx_file}");
            if let Some(ids) = self.by_stem.get(&probe) {
                out.extend(ids.iter().copied());
                return;
            }
        }
        if let Some(ids) = self.by_dir.get(&norm)
            && ids.len() <= MAX_SUFFIX_HITS
        {
            out.extend(ids.iter().copied());
        }
    }
}

pub(crate) fn is_non_code_lang(lang: &str) -> bool {
    matches!(
        lang,
        "markdown" | "yaml" | "toml" | "css" | "binary" | "generated"
    )
}

pub(crate) fn is_same_dir_pkg_lang(lang: &str) -> bool {
    matches!(lang, "go" | "java" | "csharp" | "kotlin" | "swift")
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn strip_ext(path: &str) -> &str {
    match path.rsplit_once('.') {
        Some((stem, ext)) if !ext.contains('/') => stem,
        _ => path,
    }
}

fn normalize_rel(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return String::new();
                }
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn join_rel(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        normalize_rel(rel)
    } else {
        normalize_rel(&format!("{dir}/{rel}"))
    }
}

fn rust_crate_src(src_path: &str) -> &str {
    if let Some(idx) = src_path.find("/src/") {
        &src_path[..idx + 4]
    } else if src_path.starts_with("src/") {
        "src"
    } else {
        ""
    }
}

fn camel_to_snake(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Resolve all explicit import specifiers for `src_id` into intra-repo target
/// file IDs with weight [`IMPORT_WEIGHT`].
pub(crate) fn resolve_imports(
    src_id: i64,
    src_path: &str,
    src_lang: &str,
    imports: &str,
    idx: &PathIndex,
) -> HashMap<i64, i64> {
    let mut targets: HashSet<i64> = HashSet::new();
    if imports.is_empty() {
        return HashMap::new();
    }
    let dir = parent_of(src_path);
    for raw in imports.lines().map(str::trim).filter(|s| !s.is_empty()) {
        match src_lang {
            "rust" => resolve_rust(src_path, dir, raw, idx, &mut targets),
            "python" => resolve_python(dir, raw, idx, &mut targets),
            "go" => resolve_suffix_dir(raw, idx, &mut targets),
            "java" | "csharp" | "kotlin" => {
                let slash = raw.replace('.', "/");
                resolve_suffix_stem(&slash, idx, &mut targets);
            }
            "php" => {
                if raw.contains('\\') {
                    let slash = raw.trim_start_matches('\\').replace('\\', "/");
                    resolve_suffix_stem(&slash, idx, &mut targets);
                } else {
                    idx.resolve_target(&join_rel(dir, raw), &mut targets);
                }
            }
            "elixir" => {
                let slash = raw
                    .split('.')
                    .map(camel_to_snake)
                    .collect::<Vec<_>>()
                    .join("/");
                resolve_suffix_stem(&slash, idx, &mut targets);
            }
            "swift" => {
                let probe = format!("Sources/{raw}");
                idx.resolve_target(&probe, &mut targets);
                resolve_suffix_stem(raw, idx, &mut targets);
            }
            _ => {
                // Relative or repo-root path (TS/JS/C/C++/Ruby/Dart/SQL/Shell/HCL/Zig/Proto/GraphQL/YAML/CSS).
                let cleaned = raw
                    .strip_prefix("package:")
                    .and_then(|r| r.split_once('/').map(|(_, p)| format!("lib/{p}")))
                    .unwrap_or_else(|| raw.to_string());
                if cleaned.starts_with('.') {
                    idx.resolve_target(&join_rel(dir, &cleaned), &mut targets);
                } else {
                    idx.resolve_target(&cleaned, &mut targets);
                    idx.resolve_target(&join_rel(dir, &cleaned), &mut targets);
                    if cleaned.contains('/') {
                        resolve_suffix_stem(strip_ext(&cleaned), idx, &mut targets);
                    }
                }
            }
        }
    }
    targets.remove(&src_id);
    targets
        .into_iter()
        .map(|dst| (dst, IMPORT_WEIGHT))
        .collect()
}

fn resolve_rust(src_path: &str, dir: &str, raw: &str, idx: &PathIndex, out: &mut HashSet<i64>) {
    if let Some(m) = raw.strip_prefix("mod:") {
        let stem = strip_ext(src_path);
        let file_name = src_path.rsplit('/').next().unwrap_or(src_path);
        if matches!(file_name, "lib.rs" | "main.rs" | "mod.rs") {
            idx.resolve_target(&join_rel(dir, &format!("{m}.rs")), out);
            idx.resolve_target(&join_rel(dir, &format!("{m}/mod.rs")), out);
        } else {
            idx.resolve_target(&format!("{stem}/{m}.rs"), out);
            idx.resolve_target(&format!("{stem}/{m}/mod.rs"), out);
            idx.resolve_target(&join_rel(dir, &format!("{m}.rs")), out);
        }
        return;
    }
    let segs: Vec<&str> = raw.split("::").filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return;
    }
    let (base_dir, rest): (String, &[&str]) = match segs[0] {
        "crate" => (rust_crate_src(src_path).to_string(), &segs[1..]),
        "self" => (dir.to_string(), &segs[1..]),
        "super" => {
            let mut up = dir.to_string();
            let mut k = 0;
            while segs.get(k) == Some(&"super") {
                up = parent_of(&up).to_string();
                k += 1;
            }
            (up, &segs[k..])
        }
        other => {
            if let Some(root) = idx.crate_roots.get(other) {
                if segs.len() == 1 {
                    idx.resolve_target(&format!("{root}/lib.rs"), out);
                    return;
                }
                (root.clone(), &segs[1..])
            } else {
                return;
            }
        }
    };
    // Try longest module prefix first (e.g. `crate::a::b::Item` -> `src/a/b.rs`, `src/a/b/mod.rs`, `src/a.rs`, `src/lib.rs`).
    for len in (1..=rest.len()).rev() {
        let sub = rest[..len].join("/");
        let before = out.len();
        idx.resolve_target(&join_rel(&base_dir, &format!("{sub}.rs")), out);
        idx.resolve_target(&join_rel(&base_dir, &format!("{sub}/mod.rs")), out);
        if out.len() > before {
            return;
        }
    }
    if !base_dir.is_empty() {
        idx.resolve_target(&format!("{base_dir}/lib.rs"), out);
    }
}

fn resolve_python(dir: &str, raw: &str, idx: &PathIndex, out: &mut HashSet<i64>) {
    let dots = raw.bytes().take_while(|&b| b == b'.').count();
    let rest = &raw[dots..];
    let mut base = dir.to_string();
    if dots > 1 {
        for _ in 0..(dots - 1) {
            base = parent_of(&base).to_string();
        }
    }
    let parts: Vec<&str> = rest.split('.').filter(|s| !s.is_empty()).collect();
    if dots > 0 {
        for len in (1..=parts.len()).rev() {
            let sub = parts[..len].join("/");
            let before = out.len();
            idx.resolve_target(&join_rel(&base, &format!("{sub}.py")), out);
            idx.resolve_target(&join_rel(&base, &format!("{sub}/__init__.py")), out);
            if out.len() > before {
                return;
            }
        }
        if parts.is_empty() && !base.is_empty() {
            idx.resolve_target(&format!("{base}/__init__.py"), out);
        }
    } else if !parts.is_empty() {
        for len in (1..=parts.len()).rev() {
            let sub = parts[..len].join("/");
            let before = out.len();
            idx.resolve_target(&format!("{sub}.py"), out);
            idx.resolve_target(&format!("{sub}/__init__.py"), out);
            idx.resolve_target(&join_rel(dir, &format!("{sub}.py")), out);
            if out.len() > before {
                return;
            }
        }
        resolve_suffix_stem(&parts.join("/"), idx, out);
    }
}

fn resolve_suffix_dir(raw: &str, idx: &PathIndex, out: &mut HashSet<i64>) {
    let segs: Vec<&str> = raw.split('/').filter(|s| !s.is_empty()).collect();
    for start in 0..segs.len() {
        let sub = segs[start..].join("/");
        if let Some(ids) = idx.by_dir.get(&sub)
            && ids.len() <= MAX_SUFFIX_HITS
        {
            out.extend(ids.iter().copied());
            return;
        }
    }
}

fn resolve_suffix_stem(slash: &str, idx: &PathIndex, out: &mut HashSet<i64>) {
    let segs: Vec<&str> = slash.split('/').filter(|s| !s.is_empty()).collect();
    for take in [3usize, 2, 1] {
        if segs.len() >= take {
            let key = segs[segs.len() - take..].join("/");
            if let Some(ids) = idx.by_suffix.get(&key) {
                out.extend(ids.iter().copied());
                return;
            }
        }
    }
}

/// Two-tier outgoing edge calculation shared by both full and incremental sync
/// so their outputs are bit-for-bit identical:
/// 1. Explicit imports resolve first (weight [`IMPORT_WEIGHT`]). If any resolve,
///    token matches only boost those explicit targets (and same-directory
///    package peers for Go/Java/C#/Kotlin/Swift), suppressing spurious global
///    identifier matches.
/// 2. If no explicit imports resolve, fall back to identifier matching (`defs`).
pub(crate) fn compute_file_edges(
    src_id: i64,
    src_path: &str,
    src_lang: &str,
    src_imports: &str,
    src_tokens: &[u32],
    idx: &PathIndex,
    defs: &HashMap<u32, Vec<i64>>,
) -> HashMap<i64, i64> {
    if is_non_code_lang(src_lang) {
        return resolve_imports(src_id, src_path, src_lang, src_imports, idx);
    }
    let explicit = resolve_imports(src_id, src_path, src_lang, src_imports, idx);
    if !explicit.is_empty() {
        let mut w: HashMap<i64, i64> = explicit.keys().map(|&dst| (dst, 0)).collect();
        let same_dir_pkg = is_same_dir_pkg_lang(src_lang);
        for tok in src_tokens {
            if let Some(gs) = defs.get(tok) {
                for &g in gs {
                    if g == src_id {
                        continue;
                    }
                    if let Some(v) = w.get_mut(&g) {
                        *v += 1;
                    } else if same_dir_pkg && idx.same_dir(src_id, g) {
                        *w.entry(g).or_default() += 1;
                    }
                }
            }
        }
        for &dst in explicit.keys() {
            if let Some(v) = w.get_mut(&dst)
                && *v < IMPORT_WEIGHT
            {
                *v = IMPORT_WEIGHT;
            }
        }
        return w;
    }
    // Fallback: identifier matching when no explicit intra-repo imports resolved.
    let mut w: HashMap<i64, i64> = HashMap::new();
    for tok in src_tokens {
        if let Some(gs) = defs.get(tok) {
            for &g in gs {
                if g != src_id {
                    *w.entry(g).or_default() += 1;
                }
            }
        }
    }
    w
}

/// Path tokens extracted from added/removed paths to identify untouched files
/// whose raw `imports` might now resolve differently.
pub(crate) fn mutated_path_keys(paths: &[String]) -> HashSet<String> {
    let mut keys = HashSet::new();
    for p in paths {
        let stem = strip_ext(p);
        for seg in stem.split('/').filter(|s| s.len() >= 2) {
            keys.insert(seg.to_string());
            keys.insert(seg.replace('-', "_"));
        }
    }
    keys
}

pub(crate) fn imports_touch_keys(imports: &str, keys: &HashSet<String>) -> bool {
    if imports.is_empty() || keys.is_empty() {
        return false;
    }
    imports
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .any(|tok| {
            tok.len() >= 2
                && (keys.contains(tok)
                    || keys.contains(&tok.to_ascii_lowercase())
                    || keys.contains(&camel_to_snake(tok)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// int-3pwkc6#ac2: explicit imports resolve intra-repo targets across
    /// languages and suppress spurious edges from common symbol names defined
    /// in unrelated modules.
    #[test]
    fn explicit_imports_resolve_and_suppress_spurious_identifier_edges() {
        let files = vec![
            (1, "src/app.ts".to_string(), "typescript".to_string()),
            (2, "src/auth.ts".to_string(), "typescript".to_string()),
            (3, "src/unrelated.ts".to_string(), "typescript".to_string()),
            (4, "crates/core/src/lib.rs".to_string(), "rust".to_string()),
            (
                5,
                "crates/core/src/store.rs".to_string(),
                "rust".to_string(),
            ),
            (6, "crates/app/src/main.rs".to_string(), "rust".to_string()),
            (7, "pkg/api.py".to_string(), "python".to_string()),
            (8, "pkg/db.py".to_string(), "python".to_string()),
            (9, "lib/payments/money.ex".to_string(), "elixir".to_string()),
            (
                10,
                "lib/payments/ledger.ex".to_string(),
                "elixir".to_string(),
            ),
            (11, "infra/main.tf".to_string(), "hcl".to_string()),
            (
                12,
                "infra/modules/vpc/main.tf".to_string(),
                "hcl".to_string(),
            ),
        ];
        let idx = PathIndex::build(&files);
        let common_tok = crate::extract::tok_hash("Config");
        let auth_tok = crate::extract::tok_hash("authenticate");
        let mut defs: HashMap<u32, Vec<i64>> = HashMap::new();
        // Both src/auth.ts (2) and src/unrelated.ts (3) export `Config`.
        defs.insert(common_tok, vec![2, 3]);
        defs.insert(auth_tok, vec![2]);

        // app.ts explicitly imports ./auth and mentions `Config` and `authenticate`.
        let app_edges = compute_file_edges(
            1,
            "src/app.ts",
            "typescript",
            "./auth",
            &[common_tok, auth_tok],
            &idx,
            &defs,
        );
        assert_eq!(app_edges.get(&2), Some(&2));
        assert!(
            !app_edges.contains_key(&3),
            "spurious identifier edge to unrelated.ts must be suppressed: {app_edges:?}"
        );

        // Rust cross-crate + mod resolution.
        let main_edges = resolve_imports(
            6,
            "crates/app/src/main.rs",
            "rust",
            "core::store::Open",
            &idx,
        );
        assert!(main_edges.contains_key(&5), "{main_edges:?}");
        let lib_edges = resolve_imports(4, "crates/core/src/lib.rs", "rust", "mod:store", &idx);
        assert!(lib_edges.contains_key(&5), "{lib_edges:?}");

        // Python relative import.
        let py_edges = resolve_imports(7, "pkg/api.py", "python", ".db", &idx);
        assert!(py_edges.contains_key(&8), "{py_edges:?}");

        // Elixir module alias (CamelCase -> snake_case).
        let ex_edges = resolve_imports(
            10,
            "lib/payments/ledger.ex",
            "elixir",
            "Payments.Money",
            &idx,
        );
        assert!(ex_edges.contains_key(&9), "{ex_edges:?}");

        // Terraform module directory source.
        let tf_edges = resolve_imports(11, "infra/main.tf", "hcl", "./modules/vpc", &idx);
        assert!(tf_edges.contains_key(&12), "{tf_edges:?}");

        // Fallback still works when a file has no resolved explicit imports.
        let fallback = compute_file_edges(
            1,
            "src/app.ts",
            "typescript",
            "react",
            &[common_tok],
            &idx,
            &defs,
        );
        assert_eq!(fallback.get(&2), Some(&1));
        assert_eq!(fallback.get(&3), Some(&1));
    }
}
