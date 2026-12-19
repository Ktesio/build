+++
id = "dec-3fyqb3"
kind = "decision"
title = "Limit the shared Git fixture to six verification targets"
created = "2026-12-19"
links = ["implements:int-etgjf4"]
paths = ["crates/ktesio-cli/tests/support/verify_repo.rs"]
tags = ["test", "bench"]
+++

Keep the six test binaries separate. Each includes `support/verify_repo.rs` by path. The fixture owns the temporary tree, Git identity, private HOME, child processes and cleanup. The targets choose the apps directory and seed their own config and files. Direct Git used to inherit the runner's HOME and signing settings. The regression in `verify_merge_junk` checks Git's expansion of `~/probe` and cleanup after a symlink scenario.

The targets are `verify_docs_follow_up_lenses`, `verify_free_text_trailers`, `verify_follow_up_message`, `verify_held_scope`, `verify_held_new` and `verify_merge_junk`. They kept 4, 5, 4, 5, 9 and 4 tests. On each version, one run per target and three combined runs gave 124 passes, no flakes and no leftover fixture directories.

- Imports through the last Repo implementation, counting the shared file once, fell from 779 to 392 lines (49.7%). Excluding 174 unchanged lines of scenario methods gives 605 to 218 setup lines (64.0% fewer).
- Six warm rebuild pairs on macOS arm64, stable Rust 1.100.1, three jobs, incremental and dev/test debuginfo off. Alternate which version goes first. Rewrite the six test sources each time, keep dependencies warm and use the six-target check with `--no-run`. Count user plus system CPU for Cargo and children. Median CPU rose from 3.022 to 3.064 s (sample SD 0.046 and 0.055 s). The paired changes ranged from −71 to +108 ms, mean +16 ms, SD 74 ms. Three pairs went each way.
- The six executables reported by Cargo totaled 9,266,368 bytes before and 9,318,320 after on every pair (+51,952 bytes, 0.56%). The comparison includes the new assertions.

Setup shrank by more than the 25% goal. Binary size increased and there is no clear compile CPU saving, so stop at these six.
