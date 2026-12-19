+++
id = "int-tp7b8n"
kind = "intent"
title = "Report whether the intended host is ready after installation or refresh"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/src/doctor.rs"]
+++

A successful doctor exit can hide missing host-specific capabilities. Preserve the reason for a skipped refresh and direct the operator to the appropriate action.

ac1: Preserve dec-kjed14 and dec-cgchap, global exit codes, deliberate deletions and consent. Report actionable host-specific skips in JSON and terminal output without prompting for --yes except for user-level consent.
ac2: Test a new host, deliberate deletion, missing executable, partial capability and refused consent. Use --json in the setup guide, inspect the requested host’s actual rows and keep the guide under 1,200 tokens.
