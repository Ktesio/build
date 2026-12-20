#!/usr/bin/env python3
"""Compare matched rewrites in two disposable copies of the v0.0.38 records."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import runpy
import sqlite3
import subprocess
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
HOLD = runpy.run_path(str(HERE / "bench-holdout.py"))
BENCH = runpy.run_path(str(HERE / "bench-recall.py"))
SOURCE = "9884de01774944597155472cf8378e81e6741d78"


def populate(root, groups, explain):
    questions = []
    for group in groups:
        old = group["old"]
        if "prior" in group:
            HOLD["record"](root, old, **group["prior"])
        path = root / ".ktesio/decisions" / f"{old}.md"
        _, header, original = path.read_text().split("+++", 2)
        fields = tomllib.loads(header)
        metadata = {k: fields[k] for k in ("paths", "links", "subject", "tags") if k in fields}
        for item in group["successors"]:
            body = item.get("body", original.strip())
            if explain:
                body = item["explanation"] + " " + body
            HOLD["record"](root, item["id"], item.get("title", fields["title"]), body,
                           supersedes=[old], **metadata)
            questions.extend((group["family"], item["id"], q) for q in item["queries"])
    return questions


def score(target, ids, active):
    if target not in active or not set(ids) <= active:
        raise ValueError(f"inactive target or result for {target}")
    return ids.index(target) + 1 if target in ids else None


def measure(binary, model, groups, root, env, explain):
    BENCH["clone_corpus"](str(HERE.parent), SOURCE, str(root))
    BENCH["set_model"](str(root / "ktesio.toml"), model)
    questions = populate(root, groups, explain)

    def call(*args):
        return json.loads(subprocess.check_output([binary, *args, "--json"], cwd=root, env=env))

    HOLD["guard_model"](model, call("sync").get("embeddings"))
    with closing(sqlite3.connect(root / ".ktesio/cache/index.db")) as db:
        flags = dict(db.execute("SELECT id, active FROM recs"))
    if any(flags.get(g["old"]) != 0 for g in groups):
        raise ValueError("missing or still-active predecessor")
    active = {k for k, flag in flags.items() if flag}
    rows = []
    for family, rid, query in questions:
        records = call("recall", "--text", query, "--limit", "10")["records"]
        ids = [r["id"] for r in records]
        rows.append(dict(group=family, id=rid, query=query, top=ids, rank=score(rid, ids, active)))
    return rows


def hits(rows):
    return [sum(1 for r in rows if r["rank"] and r["rank"] <= k) for k in (1, 5)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--model", default="minishlab/potion-base-8M")
    args = parser.parse_args()
    groups = json.loads((HERE / "recall_rewrite.json").read_text())
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        env = HOLD["environment"](work / "home", args.model)
        result = dict(source=SOURCE, model=args.model)
        for arm in ("control", "explained"):
            rows = measure(args.binary.resolve(), args.model, groups, work / arm, env,
                           arm == "explained")
            result[arm] = dict(hits_at_1_and_5=hits(rows), rows=rows)
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
