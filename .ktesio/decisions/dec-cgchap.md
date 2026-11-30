+++
id = "dec-cgchap"
kind = "decision"
title = "A commit that deletes the Codex entry keeps it deleted"
created = "2026-11-30"
links = ["implements:int-tyw031"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["init", "unattended"]
+++

When `.codex/config.toml` is missing and `git log --diff-filter=D` names a commit that deleted it, `ktb init` with no `--host` and `ktb update`'s refresh (which sets `KTESIO_REFRESH` on its `init --host`) skip it, naming that commit. Only a typed `--host codex` writes it back. The entry itself, with its pre-approval (dec-h1f0kh), is unchanged. Not chosen: an opt-out key in ktesio.toml.
