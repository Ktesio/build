#!/usr/bin/env python3
"""Retrieval quality: how often `ktb recall` and `ktb pack` put the right answer near the top.

scripts/bench-recall.json holds "recall" entries [question, [accepted record ids]],
"pack" entries [task, expected file], "corpus", the commit they are gated on, and "measured",
the hits on that commit with the repo's own model and with none. Two
clones are indexed and each query needs a reachable answer:
- the corpus: this repo at the pinned commit, with HEAD's ktesio.toml. The floors apply
  here, so only ktb itself can move them, never a new record (dec-6stnxt). A checkout
  without the commit fetches it from origin, depth 1.
- live: this repo at HEAD (uncommitted changes are not measured, and the script warns
  about them). Its figures come with the headroom over each floor, and a warning at one
  question or less. Questions without a target here are reported as dataset drift and
  left out of the live figures.
Prints hits, hit@1/3/5, MRR and median ms per call for each set, then the misses with
their top 3 results.

Usage: bench-recall.py path/to/ktb [--model SPEC]
  --model SPEC  set model = "SPEC" under [index] in the clones' ktesio.toml ("off" disables
                embeddings). Skips floors but still checks targets and model status.
  BENCH_RECALL_FLOOR  one figure for every floor, with --model too, for tests.
Exit: 0 ok, 1 a corpus without its targets, a floor missed on it, or a sync that did
not use the requested model in either clone.
"""
import argparse, json, math, os, shutil, sqlite3, statistics, subprocess, sys, tempfile, time, tomllib
from contextlib import closing
from pathlib import Path

from bench_lines import bench

# Floors for the repo's own model on the pinned corpus, as {k: min hit@k}. Each sits above
# the no-model result, so broken embeddings fail. "measured" in bench-recall.json holds the
# hits both ways ("on" the repo's own model, "off" none), the same on Linux and macOS.
# Room above a floor comes from better ranking (int-mga244), not from a lower floor or a
# kinder pin. Re-measure both ways when the pin moves. Earlier figures, on the records of
# their day: docs/content/docs/search.md.
FLOORS = {"recall": {1: 0.62, 5: 0.84}, "pack": {5: 0.80}}

def expected_embeddings(config, model):
    if model == "off":
        return "off (off in ktesio.toml)"
    if not model:
        settings = tomllib.loads(config.read_text(encoding="utf-8")) if config.exists() else {}
        model = settings.get("index", {}).get("model", "minishlab/potion-base-8M")
        if model.strip() in ("", "off"):
            sys.exit("HEAD disables embeddings in ktesio.toml. Pass --model off to run without them.")
    return f"on ({model})"

def set_model(path, spec):
    lines = open(path, encoding="utf-8").read().splitlines() if os.path.exists(path) else []
    out, in_index = [], False
    for line in lines:
        s = line.strip()
        if s.startswith("["):
            in_index = s == "[index]"
            out.append(line)
            if in_index:
                out.append(f'model = "{spec}"')
            continue
        if in_index and s.startswith("model"):
            continue
        out.append(line)
    if "[index]" not in [l.strip() for l in out]:
        out += ["", "[index]", f'model = "{spec}"']
    open(path, "w", encoding="utf-8").write("\n".join(out) + "\n")

def git(cwd, *args):
    return subprocess.run(["git", "-C", cwd, *args], capture_output=True, text=True)

def check_checkout_env():
    """A temporary checkout must never inherit the caller's repository or index."""
    for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR",
                 "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_SHALLOW_FILE"):
        if name in os.environ:
            sys.exit(f"cannot create a disposable checkout with {name} set")

def clone_corpus(repo, commit, dest):
    """The pinned commit alone, checked out at dest. Fetched from this repo when it has the
    commit, else from its origin: never into this repo, where depth 1 would cut history."""
    check_checkout_env()
    source = repo
    if git(repo, "cat-file", "-e", f"{commit}^{{commit}}").returncode != 0:
        source = git(repo, "remote", "get-url", "origin").stdout.strip()
        if not source:
            sys.exit(f"the pinned commit {commit} is not in this clone, and it has no origin to fetch it from")
    for args in (["init", "-q", dest], ["-C", dest, "fetch", "-q", "--depth=1", source, commit],
                 ["-C", dest, "checkout", "-q", "FETCH_HEAD"]):
        res = subprocess.run(["git", *args], capture_output=True, text=True)
        if res.returncode != 0:
            # Neither the origin nor Git's diagnostics are safe to echo with embedded credentials.
            sys.exit(f"cannot get the pinned commit {commit} (git exited {res.returncode})")

def targets(clone, data):
    """Use the same active flags as recall. A successor only counts if the question accepts it."""
    index = Path(clone, ".ktesio/cache/index.db")
    try:
        with closing(sqlite3.connect(index.as_uri() + "?mode=ro", uri=True)) as db:
            records = dict(db.execute("SELECT id, active FROM recs"))
            files = {path for path, in db.execute("SELECT path FROM files")}
    except sqlite3.Error as e:
        sys.exit(f"cannot check retrieval targets in {index}: {e}")

    ready, lost = {"recall": [], "pack": []}, []
    for q, ids in data["recall"]:
        active = [r for r in ids if records.get(r)]
        if active:
            ready["recall"].append((q, active))
        else:
            reasons = [f"{r} (superseded)" if r in records else f"{r} (missing)" for r in ids]
            lost.append(f"recall {q!r}: {', '.join(reasons) or 'no accepted ids'}")
    for q, path in data["pack"]:
        if path in files:
            ready["pack"].append((q, path))
        else:
            reason = "not indexed" if Path(clone, path).is_file() else "missing"
            lost.append(f"pack {q!r}: {path} ({reason})")
    return ready, lost

def call(args, cwd):
    t = time.perf_counter()
    res = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    ms = (time.perf_counter() - t) * 1000
    if res.returncode != 0:
        sys.exit(f"command failed: {' '.join(args)}\n{res.stderr}")
    return json.loads(res.stdout), ms

def measure(ktb, clone, data):
    """{"recall": [(question, expected, rank or None, top 3, ms)], "pack": the same}."""
    recall, pack = [], []
    for q, ids in data["recall"]:
        out, ms = call([ktb, "recall", "--text", q, "--limit", "10", "--json"], clone)
        got = [r["id"] for r in out["records"]]
        recall.append((q, ids, next((i + 1 for i, g in enumerate(got) if g in ids), None), got[:3], ms))
    for q, path in data["pack"]:
        out, ms = call([ktb, "pack", q, "--json"], clone)
        files = out["files"]
        pack.append((q, path, files.index(path) + 1 if path in files else None, files[:3], ms))
    return {"recall": recall, "pack": pack}

def hits(rows, k):
    return sum(1 for r in rows if r[2] and r[2] <= k)

def summary(name, rows):
    n = len(rows)
    at = " ".join(f"hit@{k} {hits(rows, k)}/{n} {hits(rows, k) / n:.0%}" for k in (1, 3, 5))
    mrr = sum(1 / r[2] for r in rows if r[2]) / n
    print(f"{name}: {at} MRR {mrr:.3f} median {statistics.median(r[4] for r in rows):.0f} ms/call")
    for k in (1, 5):
        bench(f"{name} hit@{k} of {n}", hits(rows, k), "hits")

def gate(name, rows, floors):
    """The corpus figures, then what missed; False under a floor."""
    summary(name, rows)
    for q, expected, rank, top, _ in rows:
        if rank is None or rank > 5:
            print(f"  miss {q!r}: expected {expected}, top 3 {top}")
    if name == "recall":
        # Hits below the top: what took first place shows which record to tighten.
        for q, _, rank, top, _ in rows:
            if rank and 1 < rank <= 5:
                print(f"  near {q!r}: rank {rank}, first {top[0]}")
    n, ok = len(rows), True
    for k, f in floors.items():
        if hits(rows, k) / n < f:
            print(f"  FLOOR {name} hit@{k} {hits(rows, k)}/{n} {hits(rows, k) / n:.0%} < {f:.0%}")
            ok = False
    return ok

def side(room):
    return f"{abs(room)} {'under' if room < 0 else 'above'}"

def margin(name, rows, floors, measured, mode):
    """The room over each floor on the corpus, next to the recorded hits with no model, and
    each figure that is not the recorded one of this mode ("on", "off" or another model)."""
    n, off = len(rows), measured.get("off", {}).get(name, {})
    for k, f in floors.items():
        need = math.ceil(f * n - 1e-9)
        room = hits(rows, k) - need
        none = f"; with no model {off[str(k)]}/{n}, {side(off[str(k)] - need)}" if str(k) in off else ""
        print(f"  margin {name} hit@{k}: {abs(room)} question{'' if abs(room) == 1 else 's'} "
              f"{'under' if room < 0 else 'above'} its {f:.0%} floor{none}")
    for k, was in measured.get(mode, {}).get(name, {}).items():
        if hits(rows, int(k)) != was:
            print(f"  {name} hit@{k} is {hits(rows, int(k))}/{n}, recorded {was} on {measured['date']}: "
                  'update "measured" in scripts/bench-recall.json')

def live(name, rows, pinned, floors):
    """HEAD's figures, the answers newer records pushed out, and the headroom."""
    summary(f"live {name}", rows)
    top5 = {r[0] for r in pinned if r[2] and r[2] <= 5}
    for q, expected, rank, top, _ in rows:
        if q in top5 and (rank is None or rank > 5):
            print(f"  pushed out {q!r}: expected {expected}, top 3 {top}")
    n = len(rows)
    for k, f in floors.items():
        room = hits(rows, k) - math.ceil(f * n - 1e-9)
        what = f"live {name} hit@{k} {hits(rows, k)}/{n} is {abs(room)} question{'' if abs(room) == 1 else 's'} " \
               f"{'under' if room < 0 else 'above'} its {f:.0%} floor"
        if room > 1:
            print(f"  {what}")
            continue
        what += " (reported only)"
        # On GitHub a workflow command, so a green run still shows it.
        print(f"::warning title=Recall on live records::{what}" if os.environ.get("GITHUB_ACTIONS") else f"warning: {what}")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktb")
    ap.add_argument("--model")
    a = ap.parse_args()
    check_checkout_env()
    ktb = os.path.abspath(a.ktb)
    repo = subprocess.run(["git", "-C", os.path.dirname(os.path.abspath(__file__)), "rev-parse", "--show-toplevel"],
                          check=True, capture_output=True, text=True).stdout.strip()
    data = json.load(open(os.path.join(repo, "scripts", "bench-recall.json"), encoding="utf-8"))
    forced = os.environ.get("BENCH_RECALL_FLOOR")
    floors = FLOORS if not a.model else {"recall": {}, "pack": {}}
    if forced:
        floors = {name: {k: float(forced) for k in f} for name, f in FLOORS.items()}
    if git(repo, "status", "--porcelain").stdout.strip():
        print("warning: uncommitted changes are not measured (the live figures are HEAD's)")
    tmp = tempfile.mkdtemp(prefix="ktesio-recall-")
    try:
        corpus, head = os.path.join(tmp, "corpus"), os.path.join(tmp, "repo")
        subprocess.run(["git", "clone", "--local", "-q", repo, head], check=True)
        clone_corpus(repo, data["corpus"], corpus)
        config = Path(head, "ktesio.toml")
        pinned_config = Path(corpus, "ktesio.toml")
        if config.exists():
            shutil.copy(config, pinned_config)
        else:
            pinned_config.unlink(missing_ok=True)
        expected = expected_embeddings(config, a.model)
        for tree, clone in (("pinned", corpus), ("HEAD", head)):
            if a.model:
                set_model(os.path.join(clone, "ktesio.toml"), a.model)
            sync, _ = call([ktb, "sync", "--json"], clone)
            actual = sync.get("embeddings", "missing embeddings status")
            if actual != expected:
                print(f"{tree} model mismatch: expected {expected}, got {actual}")
                if not a.model:
                    print("pass --model off to run without embeddings")
                return 1
            print(f"{tree} embeddings: {actual}")
        pinned, lost = targets(corpus, data)
        if lost:
            print(f"dataset error: no active answer (not in the corpus at {data['corpus']} or superseded)",
                  *lost, sep="\n  ")
            return 1
        print(f"records of {data['corpus'][:8]} (pinned):")
        got = measure(ktb, corpus, pinned)
        ok = True
        for name in ("recall", "pack"):
            ok = gate(name, got[name], floors[name]) and ok
            margin(name, got[name], floors[name], data.get("measured", {}), a.model or "on")
        print("records of HEAD (reported only):")
        current, gone = targets(head, data)
        for reason in gone:
            print(f"warning: dataset drift on HEAD, omitted {reason}. Update scripts/bench-recall.json")
        now = measure(ktb, head, current)
        for name in ("recall", "pack"):
            if now[name]:
                live(name, now[name], got[name], floors[name])
        if a.model and not forced:
            print(f"floors skipped (--model {a.model})")
        return 0 if ok else 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

if __name__ == "__main__":
    sys.exit(main())
