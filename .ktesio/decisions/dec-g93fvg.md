+++
id = "dec-g93fvg"
kind = "decision"
title = "Tiny argument parser instead of clap"
created = "2026-11-26"
+++

Six commands with a handful of flags. A 100-line parser in ktesio-cli/src/args.rs avoids clap's binary size and compile time. Revisit if the command surface grows past what the help text can carry.
