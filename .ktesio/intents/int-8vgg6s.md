+++
id = "int-8vgg6s"
kind = "intent"
title = "doctor says when the ktb on PATH is behind or shadows a newer install"
created = "2026-12-01"
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-hosts/src/detect.rs"]
tags = ["doctor"]
+++

`ktb doctor` showed only where the `ktb` on PATH is. A repo upgrading from ktb 0.0.8 saw `on PATH: yes` for a cargo-installed 0.0.9 while 0.0.16 was out and mise held 0.0.16 unused: nothing said to update, or that two installs competed.
ac1: when the `ktb` first on PATH is older than the latest release the update check last cached, the `on PATH` row is partial, names both versions and says to run `ktb update`. Doctor reads that cache and fetches nothing.
ac2: when a newer `ktb` comes later on PATH, the row names it and says the first one shadows it.
ac3: when mise holds a newer `ktb` than the one first on PATH, and that one is not a version mise is set to, the row names the mise install and the `mise use` command.
ac4: a current `ktb` first on PATH stays yes, with its version, and so does a mise shim that runs a version mise holds: a version mise sets is a choice, as for the daily line.
ac5: doctor asks only `ktb` copies in absolute PATH folders their version, so a relative entry never runs a repo's own `./ktb`, and asks a mise shim with auto-install off.
