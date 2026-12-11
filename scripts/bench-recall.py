#!/usr/bin/env python3
"""Retrieval quality: how often `ktb recall` and `ktb pack` put the right answer near the top.

scripts/bench-recall.json holds "recall" entries [question, [accepted record ids]] and
"pack" entries [task, expected file]. Every target is checked first; a missing record
or file means the set is stale. A committed clone of the repo (HEAD; uncommitted changes
are not measured, and the script warns about them) is indexed once and each query runs
against it. Prints count, hit@1/3/5, MRR and median ms per call for each
set, then the misses with their top 3 results.

Usage: bench-recall.py path/to/ktb [--model SPEC]
  --model SPEC  set model = "SPEC" under [index] in the clone's ktesio.toml ("off" disables
                embeddings). Reports only: the floors apply to the repo's own model.
Exit: 0 ok, 1 stale targets, a floor missed, or embeddings off without --model.
"""
import argparse, glob, json, os, shutil, statistics, subprocess, sys, tempfile, time

# Floors for the repo's own model, as {k: min hit@k}. Measured 2026-11-28:
# potion-base-8M recall hit@1 79% hit@5 95%, pack hit@5 86%; no model 62%, 81%, 77%.
# Measured 2026-11-29 with 21 more pull requests' records (about 45) in the tree:
# recall hit@1 66% hit@5 91%, pack hit@5 86%; no model 55%, 76%, 70%.
# Each floor sits above the no-model result, so broken embeddings fail. The
# questions are about this repo's own records, so every new record competes
# with the one a question expects: re-measure both ways before moving a floor.
# Models compared 2026-11-30 on 205 records (recall hit@1 / hit@5, MRR; pack hit@5):
# potion-base-8M 64% / 91%, 0.752; 89%. potion-base-32M 66% / 84%, 0.732; 91%.
# potion-retrieval-32M 60% / 83%, 0.693; 84%. potion-base-4M 60% / 90%, 0.716; 86%.
# No model 48% / 71%. The 8M default stays: the others trade hit@5 for hit@1 or lose both.
# Measured 2026-12-02, after record search weighed titles over bodies (dec-knhkz7):
# recall hit@1 69% hit@5 95%, pack hit@5 89%; no model 59%, 76%, 73% (62%, 91%, 89% and
# 50%, 71%, 73% before). With ten open pull requests' records merged: 67%, 91%, 89%; no
# model 57%, 76%, 70% (52%, 90% and 50%, 66% before).
# Measured 2026-12-08 with the OpenCode host's 15 records: recall hit@1 62% hit@5 88%
# (51 of 58), pack hit@5 86%; no model 53%, 71%, 70%. The recall hit@5 floor moves to 86%
# (dec-08m392: one question moved one place; ranking retunes did not win it back).
# Measured 2026-12-10, after the vector query took a question's content words only
# (dec-haw8kc): recall hit@1 67% hit@3 81% hit@5 86% (MRR 0.746), pack hit@5 86%; no model
# 52%, 71%, 68% (62%, 74%, 86% and MRR 0.712 before). The same with two open fix PRs merged.
# Measured 2026-12-11 with the course-correction goal's records (#285): recall hit@1 66%
# hit@3 81% hit@5 84% (49 of 58), pack hit@5 86%; no model 53%, 69%, 68%. The recall hit@5
# floor moves to 84% (dec-q290fg): one question at rank 5 moved to rank 9.
FLOORS = {"recall": {1: 0.62, 5: 0.84}, "pack": {5: 0.80}}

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

def call(args, cwd):
    t = time.perf_counter()
    res = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    ms = (time.perf_counter() - t) * 1000
    if res.returncode != 0:
        sys.exit(f"command failed: {' '.join(args)}\n{res.stderr}")
    return json.loads(res.stdout), ms

def report(name, ranks, ms, misses, floors):
    n = len(ranks)
    hit = lambda k: sum(1 for r in ranks if r and r <= k) / n
    mrr = sum(1 / r for r in ranks if r) / n
    print(f"{name}: n={n} hit@1 {hit(1):.0%} hit@3 {hit(3):.0%} hit@5 {hit(5):.0%} "
          f"MRR {mrr:.3f} median {statistics.median(ms):.0f} ms/call")
    for query, expected, top in misses:
        print(f"  miss {query!r}: expected {expected}, top 3 {top}")
    low = [f"hit@{k} {hit(k):.0%} < {f:.0%}" for k, f in (floors or {}).items() if hit(k) < f]
    for x in low:
        print(f"  FLOOR {name} {x}")
    return not low

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktb")
    ap.add_argument("--model")
    a = ap.parse_args()
    ktb = os.path.abspath(a.ktb)
    repo = subprocess.run(["git", "-C", os.path.dirname(os.path.abspath(__file__)), "rev-parse", "--show-toplevel"],
                          check=True, capture_output=True, text=True).stdout.strip()
    data = json.load(open(os.path.join(repo, "scripts", "bench-recall.json"), encoding="utf-8"))
    if subprocess.run(["git", "-C", repo, "status", "--porcelain"], capture_output=True, text=True).stdout.strip():
        print("warning: uncommitted changes are not measured (the benchmark runs on a clone of HEAD)")
    tmp = tempfile.mkdtemp(prefix="ktesio-recall-")
    try:
        clone = os.path.join(tmp, "repo")
        subprocess.run(["git", "clone", "--local", "-q", repo, clone], check=True)
        stale = [f"record {r}" for _, ids in data["recall"] for r in ids
                 if not glob.glob(os.path.join(clone, ".ktesio", "*", f"{r}.md"))]
        stale += [f"file {p}" for _, p in data["pack"] if not os.path.exists(os.path.join(clone, p))]
        if stale:
            print("stale targets (not in HEAD), update scripts/bench-recall.json:", *stale, sep="\n  ")
            return 1
        if a.model:
            set_model(os.path.join(clone, "ktesio.toml"), a.model)
        sync, _ = call([ktb, "sync", "--json"], clone)
        print(f"embeddings: {sync.get('embeddings')}")
        off = str(sync.get("embeddings") or "off").lower().startswith("off")
        if off and not a.model:
            print("embeddings are off; pass --model off to run without them")
            return 1
        floors = FLOORS if not a.model else {}
        rranks, rms, rmiss, pranks, pms, pmiss, rnear = [], [], [], [], [], [], []
        for q, ids in data["recall"]:
            out, ms = call([ktb, "recall", "--text", q, "--limit", "10", "--json"], clone)
            got = [r["id"] for r in out["records"]]
            rank = next((i + 1 for i, g in enumerate(got) if g in ids), None)
            rranks.append(rank); rms.append(ms)
            if rank is None or rank > 5:
                rmiss.append((q, ids, got[:3]))
            elif rank > 1:
                rnear.append((q, rank, got[0]))
        for q, path in data["pack"]:
            out, ms = call([ktb, "pack", q, "--json"], clone)
            files = out["files"]
            rank = files.index(path) + 1 if path in files else None
            pranks.append(rank); pms.append(ms)
            if rank is None or rank > 5:
                pmiss.append((q, path, files[:3]))
        ok = report("recall", rranks, rms, rmiss, floors.get("recall"))
        # Hits below the top: what took first place shows which record to tighten.
        for q, rank, top in rnear:
            print(f"  near {q!r}: rank {rank}, first {top}")
        ok = report("pack", pranks, pms, pmiss, floors.get("pack")) and ok
        if a.model:
            print(f"floors skipped (--model {a.model})")
        return 0 if ok else 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

if __name__ == "__main__":
    sys.exit(main())
