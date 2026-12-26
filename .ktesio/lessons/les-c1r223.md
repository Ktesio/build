+++
id = "les-c1r223"
kind = "lesson"
title = "Exercise cache error messages with concurrent checkouts"
created = "2026-12-26"
links = ["implements:int-bz39sc"]
paths = ["crates/ktesio-store/src/lib.rs"]
tags = ["storage"]
+++

A passing serial rerun of only_damage_names_the_remedy hid a cross-thread race. Opening a sibling checkout replaced the path while the original worker reported the failure. Reproduce with two workers and hold the original assertions. For example, open a missing path on the second thread before asking the first for available space.
