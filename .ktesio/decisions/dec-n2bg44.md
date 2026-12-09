+++
id = "dec-n2bg44"
kind = "decision"
title = "Headless OpenCode runs get the deny list as an inline config on a private server"
created = "2026-12-09"
links = ["touches:dec-m9ae4g"]
supersedes = ["dec-1zy47j", "qst-ddkkz5"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["run", "hosts"]
subject = "opencode-headless-deny"
+++

A headless OpenCode run starts `opencode run --standalone` with `OPENCODE_CONFIG_CONTENT` set to `{"permission":{"bash":{"<cmd> *":"deny", ...}}}`, one deny rule per `DENY` entry (dec-m9ae4g), and `--auto`, so other permissions are approved without a prompt while the denied commands stay denied.

Why: `opencode run` has no permission flag. Checked on OpenCode 2.4.5 with `opencode debug config`: by default `run` talks to a shared background service, which does not see the run's environment, so the overlay is missing. With `--standalone`, the run gets a private server and the overlay shows up as its own config source, merged over the user's files. The user's `~/.config/opencode` and the repo's `.opencode/opencode.json` stay untouched, so interactive OpenCode sessions keep their own rules. `--archived` keeps scripted runs out of the user's session list.

This answers qst-ddkkz5 and restates dec-1zy47j, which only touched it, so the question closes.
