+++
id = "int-qnbw3d"
kind = "intent"
title = "The install stamp names the ktb that last checked the files"
created = "2026-11-30"
paths = ["crates/ktesio-hosts/src/install.rs"]
tags = ["init"]
+++

After `ktb init` under 0.0.9 with no installed file changed, `.ktesio/installed` kept `0.0.8 <hash>` while doctor said the files were what 0.0.9 installs, so a gate on the stamp's version failed.

ac1: `ktb init` over every configured host writes its own version into the stamp when the stamp names an older ktb, even when the hash is the same.
ac2: A stamp from a newer ktb with the same hash is left as it is, and init does not stop over it.
ac3: An init for only some hosts still leaves the stamp alone.
