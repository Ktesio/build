+++
id = "int-ycmybv"
kind = "intent"
title = "Keep the workflow release inside the Linux size budget"
created = "2026-12-31"
paths = ["Cargo.toml"]
+++

CI measured the Linux binary over 28 MB. Keep the existing size and runtime limits and all supported languages. Validate the release build with the same checks.
Out of scope: changing dependencies or dropping features.
ac1: The release build passes startup and scale checks and the Linux CI size gate without raising its limit.
ac2: Document the release profile and retain the other benchmark gates.
