+++
id = "dec-7rcsg3"
kind = "decision"
title = "Verify checks the coverage exit status before the last percentage"
created = "2026-12-19"
links = ["implements:int-adt741", "depends_on:dec-4zgv34"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/tests/coverage_command.rs"]
tags = ["verify"]
+++

Run each applicable coverage command on every verify. A timeout or nonzero exit blocks the commit regardless of output. On success, take the last whitespace-delimited word ending in % before parsing it. Its number must be finite, in the inclusive range 0 to 100 and at least the floor. An earlier figure can describe a different file or a partial run, so falling back to it when the final measurement is malformed can approve a broken report.

Keep the command's exit result in ran.ok and the floor's verdict in pass. Identify the coverage run by its rule even when the repo also runs the same command as an ordinary check, so a failed measurement never offers a hand commit.
