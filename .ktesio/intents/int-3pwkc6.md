+++
id = "int-3pwkc6"
kind = "intent"
title = "Expanded pure-Rust language extractors and AST import-graph edges"
created = "2026-12-23"
paths = ["crates/ktesio-index/src/extract.rs", "crates/ktesio-index/src/lang.rs", "crates/ktesio-index/src/sync.rs"]
+++

Broaden ktb's code index to cover polyglot repositories and replace noisy raw identifier matching with resolved import edges while staying strictly under the 28 MB binary size ceiling. For teams working across C/C++, Swift, Ruby, PHP, Dart, SQL, Shell, HCL/Terraform, Elixir, Zig, Protobuf/GraphQL/OpenAPI, and structured config/docs.

Out of scope: bundling heavy C tree-sitter grammars that push the binary past 28 MB, or running external LSP servers at sync time.

ac1: ktesio-index extracts symbols, signatures, and doc comments for C/C++, Swift, Ruby, PHP, Dart, SQL, Shell/Bash, Terraform/HCL, Elixir, Zig, Protobuf, GraphQL, and structured YAML/TOML/Markdown without adding C grammars or exceeding the 28 MB binary budget.
ac2: cross-file module edges resolve explicit imports and module paths across supported languages before falling back to identifier matching, reducing spurious edges on common symbol names.
ac3: retrieval quality meets or exceeds all recall and pack floors in scripts/bench-recall.py, and incremental edge updates stay deterministic and bounded.
