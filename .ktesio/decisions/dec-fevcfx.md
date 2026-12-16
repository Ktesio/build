+++
id = "dec-fevcfx"
kind = "decision"
title = "A call whose host never started is metered as zero"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-nmxjee", "depends_on:dec-gh446r"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
+++

A goal run whose host CLI was missing left a `spend` row with no tokens and no cost. That reads as a call that did not say what it cost, so every later run of the goal was refused until `--reset-spend`, which also forgets the real spend.

Such a row, of a session or of a nested attempt, is now settled as zero tokens and $0.00. `exec` returns an error only when the host did not start; anything after that comes back in `ExecOut`, so an error is proof that nothing was spent. The rest of dec-nmxjee stands: a call killed before it could report stays unmetered and stops the goal.

Not chosen: settling a killed call as its last partial usage (Islam, 2026-12-16): what it spent after that is unknown, and the cap must hold.
