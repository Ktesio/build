+++
id = "dec-10pxrt"
kind = "decision"
title = "The Homebrew tap push uses a GitHub App token, not a deploy key"
created = "2026-11-27"
links = ["depends_on:dec-551w2r"]
supersedes = ["dec-ygf6h9"]
paths = [".github/workflows/release.yml"]
tags = ["release"]
subject = "release"
+++

Deploy keys are disabled by Ktesio org policy, and Islam chose (2026-11-27) to keep that policy. The homebrew job instead mints a token with actions/create-github-app-token from a Ktesio GitHub App that has only Contents read/write and is installed only on Ktesio/homebrew-tap. The token lasts an hour and is revoked at the end of the job; the app's private key (secret TAP_APP_PRIVATE_KEY) and client ID (variable TAP_APP_CLIENT_ID) never expire, so there is nothing to renew, unlike the PAT Hekma's tap job uses. The same app can serve Hekma's tap job. This replaces the deploy-key part of dec-551w2r; the rest of that record stands. The job runs on ubuntu-slim again, since it no longer needs an ssh client.
