+++
id = "dec-b06zsd"
kind = "decision"
title = "Pin ktb with mise; update leaves a mise install alone"
created = "2026-11-29"
links = ["implements:int-4ekwpx"]
paths = ["crates/ktesio-cli/src/update.rs", "docs/content/docs/getting-started.md"]
tags = ["update"]
subject = "version-pin"
+++

Asked for: a way to pin the ktb version for a repo, and a note in `.ktesio` of the version that last ran `ktb init`.

- That note exists: `.ktesio/installed` (dec-k2y4mv).
- No pin in ktesio.toml: by the time ktb reads it the binary is already chosen, so a pin there could only refuse to run.
- mise is the documented way: `"github:Ktesio/build" = "X.Y.Z"` in mise.toml (checked with mise 2026.9.17). To move the pin: set the version, `mise install`, `ktb init`, commit both.
- Code, so the docs hold: `ktb update` replaced a ktb from mise inside mise's `installs/<name>/<version>/` folder. It now reports method `mise`, replaces nothing and exits 3 with the way to move the pin, and the daily line about a newer version stays quiet.

Left for later: `install.sh` and `install.ps1` still replace a ktb from mise. Not chosen: `ktb update` editing mise.toml.
