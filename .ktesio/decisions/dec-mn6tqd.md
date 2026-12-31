+++
id = "dec-mn6tqd"
kind = "decision"
title = "Optimize only the bundled SQLite release build for size"
created = "2026-12-31"
links = ["implements:int-ycmybv"]
paths = ["Cargo.toml"]
subject = "sqlite-size"
+++

The workflow binary reached 28.118 MB in Linux CI. Keep the 28 MB limit (dec-87434f) and all features. A local macOS release build with only libsqlite3-sys set to opt-level s went from 25,434,352 to 24,774,032 bytes. Startup, scale, pack and pinned recall still passed. Keep the Linux gate and repeat those measurements when changing SQLite or the release profile.
