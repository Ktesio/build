+++
id = "int-6215cs"
kind = "intent"
title = "Downloads end, updates roll back safely, and verify runs the checks a change needs"
created = "2026-12-16"
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-embed/src/convert.rs", "crates/ktesio-cli/src/doctor.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["release", "doctor", "verify"]
+++

A download that stalls can hold a command for half an hour, and over MCP it holds every other tool. Doctor says `on PATH: yes` for a `ktb` that cannot start, while every host that runs it fails. `ktb update` waits without end for a new binary that hangs, leaves files behind when it is killed, and keeps people on a release that was withdrawn. And verify runs every check for every change. For people who update `ktb`, run it on bad networks or work in a repo with several slow checks.

Out of scope: keeping the previous binary after an update, a flag to go to a chosen version, changing a mise pin or a Homebrew formula.

ac1: every model and update download stops when it gets under 1 KB/s for 30 s, and starts no retry once the time limit of one try has passed.
ac2: a ktb waiting for another one that fetches the same model waits longer than that fetch can take.
ac3: while an MCP `sync` runs, a ping and the read tools are answered; a write tool or a verify sent meanwhile runs after it, in the order sent.
ac4: doctor's `on PATH` row is `no`, with the reason and what to do, when the first `ktb` on PATH cannot be started or fails without giving a version.
ac5: a `ktb` that another process is still writing is tried again before doctor counts it as broken; one that is slow, or prints something else, is not called broken.
ac6: `ktb update` gives the new binary 10 s to say its version, then stops it, reports that and keeps the installed one.
ac7: `ktb update` removes what a killed update left beside the binary, and leaves alone the files of an update still running.
ac8: on Windows the replaced binary gets a name of its own, so one an old session still runs does not block the next update.
ac9: when the running version is yanked, `ktb update` installs the newest version that is not, also an older one, for a release binary and a cargo install, and says the running one was withdrawn; the dry run says the same and installs nothing.
ac10: for Homebrew and mise it installs nothing on such a rollback, exits 3 and prints the steps; the daily line at a terminal names the withdrawn version too.
ac11: after a rollback that leaves an index the older version will not take, the reply says to run `ktb sync --full`.
ac12: `ktb update` checks the provenance of what it downloads before it installs it, and installs nothing when the check fails or cannot be made.
ac13: a `[verify]` command can name the paths it covers, and then runs only when a changed file is under one of them; one without paths always runs.
ac14: every command runs when the list of changed files is empty or unknown, and the reply names the commands left out.
