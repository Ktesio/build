+++
id = "int-qjxq2e"
kind = "intent"
title = "Keep storage and embedding manifests limited to directly used dependencies"
created = "2026-12-19"
paths = ["crates/ktesio-store/Cargo.toml", "crates/ktesio-embed/Cargo.toml"]
+++

Unnecessary direct dependency entries obscure what each crate needs.
Out of scope: removing transitive libraries still in use or claiming a binary size reduction.

ac1: Store builds and tests independently without direct serde and serde_json, and embed does so without direct serde, retaining serde_json. The workspace lockfile and package manifests remain consistent.
