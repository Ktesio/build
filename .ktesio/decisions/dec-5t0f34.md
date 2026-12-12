+++
id = "dec-5t0f34"
kind = "decision"
title = "The embedding model is untrusted input: bounded fetch, checked parsing, user folders never cleaned"
created = "2026-12-12"
links = ["implements:int-p3rsze", "depends_on:dec-8n0gyv"]
paths = ["crates/ktesio-embed"]
tags = ["embeddings", "security"]
subject = "embedding-model-input"
+++

Builds on dec-8n0gyv. The embedding model is input ktb does not control: a hub download or a folder named by `[index] model`. It is now read as untrusted.

- Download: curl with `--proto =https,file`, `--proto-redir =https`, `--max-filesize` 1 GiB and `--max-time` 600 s a file, the flags `ktb update` uses. `file` stays for local mirrors set with `KTESIO_HF_ENDPOINT`. A local model file over 1 GiB is refused before it is read. The default model's weights are about 30 MB and the largest potion models about 130 MB.
- Parsing: every count, shape and offset in `model.safetensors`, `tokenizer.json` and `model.kte` is checked against the bytes there, with checked arithmetic. A bad file is an `Err`, so sync keeps going without embeddings, as with `model = "off"`. The release build aborts on a panic, which took the MCP server down and came back on every sync.
- A local folder is still honoured: it is documented, and `ktesio.toml` already runs `[verify]` commands, so it is trusted as much. `model.kte` is written next to its files and none of them is deleted. Only `fetch`, and `open` on a hub name, remove the downloaded files, and only in the cache. A hub name is checked before it becomes a cache path.

Not done: pinning the default model to a hub revision and sha256. The cache keeps only `model.kte`, so the real hashes need a fresh download; it is a follow-up.
