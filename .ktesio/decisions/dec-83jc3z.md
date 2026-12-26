+++
id = "dec-83jc3z"
kind = "decision"
title = "Pure-Rust polyglot extractors and two-tier import-graph edges"
created = "2026-12-26"
links = ["implements:int-3pwkc6"]
supersedes = ["dec-j96xej"]
paths = ["crates/ktesio-index/src/lang.rs", "crates/ktesio-index/src/scan.rs", "crates/ktesio-index/src/edges.rs", "crates/ktesio-index/src/extract.rs", "crates/ktesio-index/src/sync.rs"]
tags = ["index", "perf"]
subject = "module-edges"
+++

Core languages (Rust, TS/TSX, JS, Python, Go, Java, C#, Kotlin, plus Vue/Svelte) use tree-sitter for symbol and AST import extraction. Seventeen additional languages and structured formats (C, C++, Swift, Ruby, PHP, Dart, SQL, Shell/Bash, Terraform/HCL, Elixir, Zig, Protobuf, GraphQL, YAML/OpenAPI, TOML, Markdown, CSS/SCSS) use zero-dependency pure-Rust single-pass scanners in crates/ktesio-index/src/scan.rs so the binary stays strictly under 28 MB without bundling more C grammars.

SCHEMA is bumped to 6 to store newline-separated raw import specifiers on files.imports. Dependencies between source files (module edges showing which module uses which) are detected using a two-tier algorithm shared identically by full and incremental sync (crates/ktesio-index/src/edges.rs): explicit imports and module paths resolve intra-repo targets first (minimum weight 1, boosted by matched exported symbol tokens), suppressing spurious global identifier matches on common symbol names (while retaining same-directory package peers for Go/Java/C#/Kotlin/Swift). Files with no resolved explicit imports fall back to exported-name matching (AMBIGUOUS = 8). Incremental sync from 50,000 files up recomputes untouched files whose raw imports mention added/removed path segments or whose explicit targets had exported-symbol churn, matching full sync row-for-row. Context packs keep code files ahead of indexed docs/config files on unscoped queries.
