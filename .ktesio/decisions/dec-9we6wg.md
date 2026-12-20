+++
id = "dec-9we6wg"
kind = "decision"
title = "Group failed npm checks by the error and a safe project location"
created = "2026-12-20"
links = ["implements:int-pj3cbk"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/log.rs"]
tags = ["digest"]
subject = "failure-grouping"
+++

Keep verification output and logs separate from the digest grouping key. Skip invocation echoes, package banners, successful test counts and Node runtime scaffolding. Prefer the actual assertion or error and append a safe project-relative file location from its stack when it fits. Strip terminal colors and suppress common credential markers before retaining up to 200 characters. Keep plain output and nonzero counts as fallbacks. Treat raw output as sensitive.

A single script can contain unrelated failures. Grouping by the banner makes two causes look like one repeated mistake. Keep grouping by kind and tier so the learning threshold still reflects the routing context.
