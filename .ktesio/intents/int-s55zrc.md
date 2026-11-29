+++
id = "int-s55zrc"
kind = "intent"
title = "Long titles fit; merges go through verify"
created = "2026-11-29"
tags = ["verify"]
+++

ac1: a title over 120 bytes is cut at a word, its rest opens the body, and the reply counts the bytes moved.
ac2: verify concludes a merge in progress once the merged tree passes, and refuses conflict markers.
ac3: ktb-build says how to merge.
