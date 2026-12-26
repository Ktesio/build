---
title: "Context packs"
description: "What ktb sync indexes, what a context pack contains, how it is cut to a tier budget, and how to build one."
weight: 22
extra:
  group: "concepts"
---

A context pack is the part of the project one task needs: the records that apply, the signatures of the code in scope and its neighbours, cut to a token budget. `ktb pack` builds it from an index that `ktb sync` keeps. Read this page when you want to know what your agent sees before it writes code, or when a pack looks wrong.

## What sync indexes

`ktb sync` (MCP `sync`) keeps a local index in `.ktesio/cache/index.db`. Git ignores the file. `ktb sync --full` rebuilds the index from the repo. Keep the database, since deleting it also loses [local run state](@/docs/search.md). The index holds:

- every file's symbols, with their signatures and doc lines;
- the edges between modules: resolved explicit imports and module paths first, falling back to exported identifier matching when a file has no resolved imports;
- a copy of the records;
- a full-text index of symbols and records;
- one embedding vector per exported symbol, per file and per active record.

Core languages use tree-sitter (Rust, TypeScript/TSX, JavaScript, Python, Go, Java, C#, Kotlin, plus Vue and Svelte script blocks). Additional languages and structured formats use pure-Rust single-pass extractors with no C grammars: C, C++, Swift, Ruby, PHP, Dart, SQL, Shell/Bash, Terraform/HCL, Elixir, Zig, Protobuf, GraphQL, CSS/SCSS design tokens, YAML/OpenAPI, TOML and Markdown.

Sync is incremental. It reuses cached vectors for unchanged text. To avoid starting a Git process for each lookup, Ktesio Build reads HEAD, refs and supported Git indexes directly. It falls back to Git for unsupported layouts or overrides such as `GIT_INDEX_FILE`. When a command has just run `git status`, it can also reuse Git’s metadata for clean tracked files on Unix. A file whose modified time is in whole seconds and under 2 s old when synced is hashed again on the next sync, so a same-size edit within that second is not missed. A sync with nothing to do (no file, record or commit changed, the same model file, and every row embedded) takes no write lock, reads no record and loads no model: it compares the record folders' listing and HEAD with what the index last stored. When a record folder or file is a symlink, or a record's modified time is in whole seconds and under 2 s old, it reads and compares the records instead, still without the lock. These files are skipped:

- dependency folders, build output and folders whose name starts with a dot, such as `node_modules/`, `vendor/`, `target/` and `dist/`;
- generated files, such as `*.min.js` and `*.pb.go`;
- binary files (a NUL byte in the first 8 KiB is classified as `binary` with zero symbols and no tree-sitter parse, regardless of extension); pathological source files cancel deterministically at a parse work budget;
- files git ignores;
- anything listed in `[index] skip`;
- files larger than `[index] max_file_kb` (1,024 KB by default).
- a symlink that resolves outside the repo, and anything that is not a regular file, such as a device or a FIFO: never opened, and dropped from the index if an earlier sync read it.

A listed file that is gone from disk (deleted without `git rm`), that this user may not read, or that grew past `max_file_kb` leaves the index at the next sync: `removed` counts it, and `check` calls a record on a deleted one `gone`. A disk that fails doesn't empty the index: files whose read fails with an I/O error, and all of them when none of several listed files is there, keep what was indexed, and `warning` says so. If they really are deleted, `ktb sync --full` drops them.

A first or large sync parses, inserts and embeds files in bounded chunks inside one SQLite transaction so peak memory stays bounded while keeping the update atomic.

Git says which files there are. When it can't read the checkout (another user's, no git on `PATH`), sync writes nothing, keeps the index as it was and says why in `warning`: a walk of the folders would index what git ignores. `pack` and `recall --text` then answer from that index with the same `warning`, or exit 3 when nothing is indexed yet. Run `ktb sync` again once git works. A git that hangs is stopped and sync exits 3. So does `sync --full` over an index a newer `ktb` made, which it keeps. Only a folder with no git repo is walked.

### When to run it

`pack`, `plan`, `check` and `recall --text` sync before they answer, so a pack matches the tree; when git can't list the files, or another sync writes the index for longer than 10 s, the `warning` of a `pack`, `check` or `recall` reply says it may not. Run `ktb sync` yourself, or the `ktb-sync` skill, after a pull or a branch switch: its reply lists `affected`, the records whose `paths` cover code that just changed. Those are the records to read again.

`ktb sync --full` parses every file again. Use it only when the index looks wrong, or to take back an index a newer `ktb` made (see [Search](@/docs/search.md#two-versions-on-one-cache)).

## Embeddings

Search uses full text and embeddings together. The embeddings run locally, inside the `ktb` binary: there is no service to call, and no network at query time once the model is on the machine.

- **The model.** `minishlab/potion-base-8M` by default, a static [model2vec](https://github.com/MinishLab/model2vec) model.
- **The one download.** `ktb init` fetches the model with `curl` into the user cache folder after it writes its files, once per machine, over https only, at most 1 GiB a file. Every repo on the machine shares it. When init can't fetch it, init still succeeds and its reply says `embeddings: off (model not fetched: <why>; run ktb sync)`.
- **How long a fetch may take.** `ktb init`, `ktb sync` and the MCP `sync` tool fetch a missing model with the full limits: three tries a file, 10 s to connect, each try cut off after 10 minutes or once it gets under 1 KB/s for 30 s, and no retry once 10 minutes have passed. When another session is fetching it, they wait for it under a lock (up to 61 minutes, longer than a fetch can take), then load its copy. They try every time they find the model missing. The sync that `pack`, `recall --text`, `plan`, `verify`, `check` and `import` run first tries at most once an hour, with one try, 3 s to connect and 30 s a file, and doesn't wait for another session's fetch, so a dead network costs those commands about 3 s. `KTESIO_HOME` moves the folder.
- **Another model, or none.** Set `[index] model` to a hub name, to a local folder that holds a model, or to `off`. Conversion writes `model.kte2` beside the original files. Existing `model.kte` files still work. The next sync after a change of model embeds everything again.
- **Without a model.** Search falls back to full text plus graph walks, as it does when the model files are broken. The `embeddings` row of `ktb doctor` says when that is the case, and why: `model not fetched: run ktb sync` when the model was never fetched. Doctor fetches nothing.

[Storage and search](@/docs/search.md) covers the tables, the search pipeline, the measurements, and how the model was chosen.

## What `pack` returns

`ktb pack` (MCP `pack`) returns what one task needs to know, as Markdown cut to the tier's token budget.

### What a pack contains

A pack has up to eight sections, in this order:

| Section | Holds |
| --- | --- |
| Controls | every control with no `paths`: the rules `verify` enforces repo-wide |
| Lessons | every lesson with no `paths` |
| Repo decisions | every decision with no `paths`, one line each |
| Task | the intent in full when you pass a record id; for a task id, the task's goal, files, check, intent and the text of the acceptance checks it covers; else your task text |
| Related records | the records you name (for a task id: its intent, the records the intent links to and the task's assumptions), the records they link to, the records whose `paths` cover the code in scope, and the best record search hits |
| Code in scope | each file in scope: path, language, line count, and the signature and doc line of each exported symbol |
| Neighbouring modules | the modules that use those files and the modules they use, up to 10 |
| Search hits | other files that search found for the task, up to 8, with only the symbols that matched |

Repo-wide records come first so the host's prompt cache can reuse that prefix. A record's full text appears only once. If you pass a control or lesson as the task, its text goes under Task. A repo decision can have both a one-line summary in the prefix and full details under Task or Related records.

The files in scope are, in order: the ones you pass, the `paths` of the record you pass (for a task id, the task's `files`, or its intent's `paths` when it has none), files the task text names, and files that define a symbol the task text names. When none of those gives a file, the top four search hits are the scope. A pack takes at most 24 files in scope, and lists at most 40 symbols for one file before it only names the rest.

The reply also lists `ids` (the records included) and `files`, with `tokens`, `budget` and `cached`.

### Tier budgets

A pack is cut to the token budget of the task's tier:

| Tier | Default budget | Key |
| --- | --- | --- |
| fast | 4,000 tokens | `[budgets] fast` |
| balanced | 12,000 tokens | `[budgets] balanced` |
| deep | 30,000 tokens | `[budgets] deep` |

The estimate counts the UTF-8 bytes of the complete Markdown, including headings and line breaks. Divide by 3.5 and round up once. The same limit applies to cached packs.

`pack` reserves room for the header, a one-line task summary if you gave a task, and the id and title of each repo-wide control and each control covering a file in scope. For example, if a planned task names `src/new.rs` or you pass `--file src/new.rs`, controls for `src/*.rs` and `src/new.rs` apply even before you create the file.

If these items cannot fit, the CLI exits 2 and reports the minimum token budget. Choose a larger tier or raise its limit in `[budgets]` in `ktesio.toml`.

The task gets first choice of the remaining space, followed by controls and lessons, named records, code in scope and records tied to it, repo decisions, neighbours and search hits. Each item goes in whole when it fits. Otherwise `pack` tries a shorter form, such as the first signatures for a file. Neighbours and search hits get their whole form only while the pack is under half its budget.

[Budgets and cost](@/docs/budgets.md#token-budgets) covers the other token budgets.

### Build a pack

Agents call `pack` before they read code. The `ktb-build` skill does it for the goal and again for each task it runs inline. You can run it to see what they get:

```sh
ktb pack int-0ke8et                                      # the pack for an intent
ktb pack tsk-4fq2mx --tier deep                          # the pack for a planned task, at its tier
ktb pack "add transfer fees" --file src/pay --tier fast  # free text, a folder in scope, the fast budget
ktb pack --id dec-azbncm --file crates/ktesio-mcp/src/lib.rs               # one record and one file
```

| Argument | What it does |
| --- | --- |
| a record id | uses that record as the task, with its `paths` and links |
| a task id | uses that planned task (`tsk-...` from `plan`): its goal, files, intent and checks. An unknown one is an error |
| free text | describes the task. Name files and symbols in it: they join the scope |
| `--file` | a file, folder or glob the task touches. Repeat |
| `--id` | a record to include. Repeat |
| `--tier` | `fast`, `balanced` (the default) or `deep` |

If you rewrite an intent after planning, `ktb pack <task-id>` and MCP `pack` refuse the old task even if its pack is cached. A check can keep its number and mean the opposite, or disappear altogether. `ktb run` stops before starting the host for that task. The error names both intent ids. Close the old slice with `ktb plan --close <slice>` and plan the new intent.

A status-only move keeps the checks. The pack cites the new intent id. If you amend the task, the next pack uses the amended plan.

On a terminal the last line reports the size, as in this example:

```text
-- ~3120 tokens (estimated) of 4000 · 9 records · 6 files · 14 ms
```

Packs are cached until the index changes, or for a task id until the task is amended, and each `ktb` version keeps its own, so asking twice costs nothing. A sync clears the cache in the same transaction as its index writes, so one that fails part way never leaves a stale pack behind. To put a record in more packs, give it `paths`: see [Records](@/docs/records.md).
