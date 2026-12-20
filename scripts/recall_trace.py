#!/usr/bin/env python3
"""Replay versioned record snapshots with the test-only Rust rank trace."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from recall_pair import BENCH, ROOT, compare

TAGS = ("v0.0.35", "v0.0.36", "v0.0.37", "v0.0.38")


def families(questions):
    """Connect all overlapping accepted sets, including superseded IDs."""
    groups = {}
    for _, ids in questions:
        merged = set(ids)
        for key in ids:
            merged.update(groups.get(key, ()))
        for key in merged:
            groups[key] = merged
    return [min(groups[ids[0]]) for _, ids in questions]


def classify(row):
    active = {r["id"]: r for r in row["candidates"]
              if r["active"] and r["id"] in row["expected"]}
    if not active:
        raise ValueError(f"No active target for {row['query']}")
    row["excluded"] = all(r["fixed_rank"] is None for r in active.values())
    row["rank"] = next((i for i, rid in enumerate(row["order"][:10], 1) if rid in active), None)
    row["tied"] = any(r["tied"] and r["fixed_rank"] == row["rank"] for r in active.values())
    return row


def summary(rows):
    ranks = [r["rank"] for r in rows]
    return dict(hits=[sum(1 for n in ranks if n and n <= k) for k in (1, 3, 5)],
                mrr10=sum(1 / n for n in ranks if n) / len(ranks),
                excluded=sum(r["excluded"] for r in rows))


def delta(old, new):
    def ranks(rows):
        return [(r["query"], r["expected"], r["rank"]) for r in rows]
    result = compare(ranks(old), ranks(new))
    result["tie_involved"] = [i for i, (a, b) in enumerate(zip(old, new), 1)
                              if a["rank"] != b["rank"] and (a["tied"] or b["tied"])]
    return result


def page(binary, repo, query, limit, skip=0):
    out, _ = BENCH["call"]([binary, "recall", "--text", query, "--limit", str(limit),
                            "--skip", str(skip), "--json"], repo)
    return [r["id"] for r in out["records"]]


def check_pages(binary, repo, row):
    expected = row["order"][:10]
    query = row["query"]
    for limit in (1, 5, 10):
        if page(binary, repo, query, limit) != expected[:limit]:
            raise ValueError(f"CLI prefix mismatch at {limit} for {query}")
    if page(binary, repo, query, 5, 5) != expected[5:]:
        raise ValueError(f"CLI second page mismatch for {query}")


def trace(binary, repo, spec, work, queries, snapshot, mode):
    config = repo / "ktesio.toml"
    shutil.copyfile(ROOT / "ktesio.toml", config)
    if spec:
        BENCH["set_model"](str(config), spec)
    sync, _ = BENCH["call"]([binary, "sync", "--json"], repo)
    expected = BENCH["expected_embeddings"](config, spec)
    if sync.get("embeddings") != expected:
        raise ValueError(f"expected {expected}, got {sync.get('embeddings')}")
    model = spec or expected.removeprefix("on (").removesuffix(")")
    source = work / "questions.json"
    dest = work / "rows.jsonl"
    source.write_text(json.dumps(queries))
    dest.unlink(missing_ok=True)
    env = dict(os.environ, KTB_TRACE_ROOT=str(repo), KTB_TRACE_INPUT=str(source),
               KTB_TRACE_OUTPUT=str(dest), KTB_TRACE_MODEL=model)
    subprocess.run(["cargo", "test", "--locked", "--quiet", "-p", "ktesio-context", "--lib",
                    "--", "--ignored", "--exact", "trace::trace_index"], cwd=ROOT, env=env, check=True)
    rows = [json.loads(line) for line in dest.read_text().splitlines()]
    for idx, (row, family, (q, ids)) in enumerate(zip(rows, families(queries), queries, strict=True), 1):
        if (row["query"], row["expected"]) != (q, ids):
            raise ValueError(f"trace mismatch for {q}")
        row.update(snapshot=snapshot, mode=mode, model=model, question=idx, family=family)
        classify(row)
        check_pages(binary, repo, row)
    return rows


def replay(binary, refs, queries, spec, output):
    BENCH["check_checkout_env"]()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        growing = work / "growing"
        subprocess.run(["git", "clone", "--quiet", "--local", "--no-checkout", ROOT, growing],
                       check=True)
        previous = None
        for n, ref in enumerate(refs):
            sha = subprocess.check_output(["git", "rev-parse", "--verify", "--end-of-options",
                                           f"{ref}^{{commit}}"], cwd=ROOT, text=True).strip()
            fresh = work / f"clean{n}"
            BENCH["clone_corpus"](str(ROOT), sha, str(fresh))
            subprocess.run(["git", "-C", growing, "checkout", "--detach", "--quiet",
                            sha], check=True)
            clean = trace(binary, fresh, spec, work, queries, sha, "clean")
            warm = trace(binary, growing, spec, work, queries, sha, "incremental")
            subprocess.run(["git", "-C", growing, "restore", "--", "ktesio.toml"], check=True)
            for row in clean + warm:
                print(json.dumps(row), file=output)
            result = dict(snapshot=sha, clean=summary(clean), incremental=summary(warm),
                          index_history=delta(clean, warm))
            if previous:
                result["since_previous"] = delta(previous, clean)
            print(json.dumps(result), flush=True)
            previous = clean


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--model")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--refs", nargs="+", default=TAGS)
    args = parser.parse_args()
    queries = json.loads((ROOT / "scripts/bench-recall.json").read_text())["recall"]
    with args.output.open("x", encoding="utf-8") as output:
        replay(str(args.binary.resolve()), args.refs, queries, args.model, output)


if __name__ == "__main__":
    main()
