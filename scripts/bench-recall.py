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
# Each floor sits above the no-model result, so broken embeddings fail.
FLOORS = {"recall": {1: 0.70, 5: 0.88}, "pack": {5: 0.80}}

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

# TEMPORARY diagnostic (removed before merge): the vector side of each recall query.
MINE = ["int-e4tm0h", "dec-y07kd5", "dec-93k6fe", "dec-pzx8yv", "dec-54sp4c"]
TARGET = "does building context refresh the index before it runs"

def diag(ktb, clone, data):
    import re, sqlite3, struct
    def fake(i, kind, title):
        rid = f"dec-{kind}{i:05d}"
        open(os.path.join(clone, ".ktesio", "decisions", rid + ".md"), "w", encoding="utf-8").write(
            f'+++\nid = "{rid}"\nkind = "decision"\ntitle = {json.dumps(title)}\ncreated = "2026-11-29"\n+++\n\n\n')
        return rid
    words = {}
    for m in MINE:
        f = glob.glob(os.path.join(clone, ".ktesio", "*", m + ".md"))[0]
        txt = open(f, encoding="utf-8").read()
        title = re.search(r'^title = "(.*)"$', txt, re.M).group(1)
        body = txt.split("+++\n", 2)[2].strip()[:600]
        for w in re.findall(r"[A-Za-z][A-Za-z0-9_-]{2,}", title + " " + body):
            words.setdefault(w.lower(), set()).add(m[4:7])
    con = sqlite3.connect(os.path.join(clone, ".ktesio", "cache", "index.db"))
    def vecs():
        out = {}
        for rid, v in con.execute("SELECT r.id, e.v FROM recs r JOIN emb e ON e.h=r.eh WHERE r.active=1"):
            out[rid] = (struct.unpack("<f", v[:4])[0], struct.unpack(f"{len(v)-4}b", v[4:]))
        return out
    real = vecs()
    qid = {q: fake(i, "q", q) for i, (q, _) in enumerate(data["recall"])}
    wid = {w: fake(i, "w", w) for i, w in enumerate(sorted(words))}
    call([ktb, "sync", "--json"], clone)
    allv = vecs()
    dot = lambda a, b: sum(x * y for x, y in zip(a[1], b[1])) * a[0] * b[0]
    print("DIAG vector lists (top 20, > 0.25, within 0.12 of the best)")
    for q, ids in data["recall"]:
        qv = allv.get(qid[q])
        if not qv:
            print(f"  DIAG {q!r}: no query vector"); continue
        sc = sorted(((dot(qv, v), r) for r, v in real.items()), reverse=True)
        top = sc[0][0]
        lst = [(s, r) for s, r in sc[:20] if s > 0.25 and s >= top - 0.12]
        pos = {r: i + 1 for i, (_, r) in enumerate(lst)}
        allpos = {r: (i + 1, s) for i, (s, r) in enumerate(sc)}
        exp = [f"{r}@{pos.get(r, 'out')}(all {allpos[r][0]}, {allpos[r][1]:.3f})" for r in ids if r in allpos]
        mine = [f"{r}@{pos.get(r, 'out')}({allpos[r][1]:.3f})" for r in MINE if r in allpos]
        print(f"  DIAG {q!r}: n={len(lst)} top={top:.3f} cut={max(0.25, top - 0.12):.3f} expected {exp} mine {mine}")
        print("    list " + " ".join(f"{r}:{s:.3f}" for s, r in lst))
        if q == TARGET:
            print("    all30 " + " ".join(f"{r}:{s:.3f}" for s, r in sc[:30]))
            ws = sorted(((dot(qv, allv[i]), w) for w, i in wid.items() if i in allv), reverse=True)
            print("    words " + " ".join(f"{w}[{','.join(sorted(words[w]))}]:{s:.2f}" for s, w in ws))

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
        try:
            diag(ktb, clone, data)
        except Exception as e:
            print("DIAG failed:", repr(e))
        return 0 if ok else 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

if __name__ == "__main__":
    sys.exit(main())
