+++
id = "int-7pqvf3"
kind = "intent"
title = "Recover verification after a lost response"
created = "2026-12-26"
paths = ["crates/ktesio-verify/src"]
+++

Preserve verification identity and outcome across reconnects and prevent overlap. Cover GitHub #433.
Out of scope: independent changes outside this milestone.
ac1: A second process can inspect an in-flight attempt and completed outcome, and cannot duplicate the write.
