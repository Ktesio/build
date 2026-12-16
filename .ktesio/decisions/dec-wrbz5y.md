+++
id = "dec-wrbz5y"
kind = "decision"
title = "A prompt over 96 KiB goes to its host on stdin, or in a file for ZCode"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "touches:dec-n2bg44"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["run", "hosts"]
subject = "host-long-prompt"
+++

Copilot, ZCode and OpenCode get their prompt as one argument. Linux refuses an argument over 128 KiB, so a long pack or a long verify failure kept the host from starting, with the advice to install it.

Up to 96 KiB (16 KiB on Windows, whose whole command line holds 32,767 characters) nothing changes. Past that, Copilot runs without `-p` and OpenCode without `-- <message>`, and both read the prompt from stdin: checked with the real CLIs (Copilot 1.0.84, OpenCode 2.5.1) against a local stand-in API, which got a 200 KB prompt whole. ZCode 0.18.4 reads no stdin, so its argument names a file, `.ktesio/cache/prompt-<pid>.md`, that is removed when the call ends. Claude, Codex and `[run] cmd` already get the prompt on stdin.

A command line the system still refuses is "prompt too long", never "is it installed".

Not chosen: stdin for every prompt (older CLIs, not checked, would change too), a file for every host (the model must then read it, which costs a turn and can be skipped), and ZCode's `--attach` (how it cuts a long text is not documented).
