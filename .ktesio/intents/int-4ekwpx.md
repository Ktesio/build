+++
id = "int-4ekwpx"
kind = "intent"
title = "A repo can pin its ktb with mise"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/update.rs", "docs/content/docs/getting-started.md"]
tags = ["update"]
+++

ac1: a `ktb` under a mise `installs` folder (found by its path, or `$MISE_DATA_DIR/installs`) reports method `mise`, and `ktb update --dry-run` says to set the version in the mise config and run `mise install`.
ac2: `ktb update` from that binary replaces nothing and exits 3 with the same instruction. With no newer release it behaves as before.
ac3: the Updating page shows the `mise.toml` pin and names `.ktesio/installed`.
