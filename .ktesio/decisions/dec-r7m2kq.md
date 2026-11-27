+++
id = "dec-r7m2kq"
kind = "decision"
title = "Release binaries: native runners, glibc 2.35, clean builds, tag equals crate version"
created = "2026-11-27"
paths = [".github/workflows/release.yml"]
subject = "release"
+++

Each target builds on a native GitHub runner (Ubuntu 22.04 x64 and arm, macOS arm, Windows), except x86_64 macOS, which cross-compiles on the arm runner with Apple's own toolchain. No cross or zig toolchains to install or trust. Linux links glibc rather than musl: musl's allocator is known to be slow under multi-threaded load, and indexing runs on rayon, and 22.04's glibc 2.35 covers current distros. Release builds use no cache, so a poisoned cache can't reach a published binary; with fat LTO most of the time is the final link anyway. A tag must equal `v` + the workspace version, so `ktesio --version` always matches the release it came from; a `-suffix` makes it a pre-release.

GitHub removes the Ubuntu 22.04 images on 17 Apr 2027. Before then the Linux legs move to 24.04 (and the README's glibc floor to 2.39) or keep 2.35 through a 22.04 sysroot or container.
