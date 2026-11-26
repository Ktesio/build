+++
id = "dec-qj1mjh"
kind = "decision"
title = "Records carry paths, tags and subject"
created = "2026-11-26"
paths = ["crates/ktesio-model/src/record.rs"]
subject = "record-format"
+++

paths (repo prefixes or globs) say what code a record covers: packs for tasks touching those files include it, and sync reports it as affected when they change. tags carry risk and topic (money, security, migration, public-api) for routing and guard. subject is a short key for what a decision settles; two active decisions with one subject are a contradiction for check. All optional, so M0 files stay valid.
