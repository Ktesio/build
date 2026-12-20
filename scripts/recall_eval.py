#!/usr/bin/env python3
"""Evaluate frozen topic families offline. Reserve --final for one locked comparison."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
HOLD = runpy.run_path(str(HERE / "bench-holdout.py"))
BENCH = runpy.run_path(str(HERE / "bench-recall.py"))
FROZEN = "6d169d93593319254cb7cdae61077dafe145b9d11f04e30c3cb782d2eaf24c49"
ORIGINAL = "c6f2560b03d4d40631f045ced986d40c20c56611eaa6157fdf9059bc64a15b6d"


def load(name, digest):
    data = (HERE / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"{name} changed. Review the labels and version the dataset.")
    return json.loads(data)


def validate(data):
    families = data["public"] + data["fixtures"]
    for key in ("family", "id"):
        if len({r[key] for r in families}) != 24 or len(families) != 24:
            raise ValueError(f"duplicate or missing {key}")
    queries = set()
    for r in families:
        if len(r["queries"]) != 2 or bool(r.get("prior")) != bool(r.get("obsolete")):
            raise ValueError(f"invalid questions for {r['family']}")
        for q in r["queries"] + ([r["obsolete"]] if "obsolete" in r else []):
            norm = " ".join(q.casefold().split())
            if not norm or norm in queries:
                raise ValueError("empty or duplicate question")
            queries.add(norm)
    for split in ("dev", "sealed"):
        rows = [r for r in families if r["split"] == split]
        counts = Counter(r["id"][:3] for r in rows)
        if len(rows) != 12 or any(counts[k] != 3 for k in HOLD["KINDS"]):
            raise ValueError(f"unbalanced {split} families")
        if sum("obsolete" in r for r in rows) != 4:
            raise ValueError(f"missing negative cases for {split}")


def summary(rows, key="rank"):
    ranks = [r[key] for r in rows]
    return dict(n=len(rows), first=ranks.count(1), five=sum(1 for n in ranks if n and n <= 5),
                mrr10=round(sum(1 / n for n in ranks if n) / len(rows), 6))


def accepted(ids, targets):
    return next((i for i, rid in enumerate(ids[:10], 1) if rid in targets), None)


def reviewed(rows, review):
    approved = {r["n"]: r for r in review if r["accept"]}
    scored = []
    for n, (ids, targets) in enumerate(rows, 1):
        extra = approved.get(n)
        primary = accepted(ids, targets)
        useful = accepted(ids, targets + ([extra["id"]] if extra else []))
        scored.append(dict(question=n, rank=primary, useful=useful))
    return dict(primary=summary(scored), useful=summary(scored, "useful"), review=review,
                gains=[dict(row, reason=approved[row["question"]]["reason"]) for row in scored
                       if row["rank"] != row["useful"]])


def obsolete_id(row):
    return row["id"][:4] + "9" + row["id"][5:]


def fixture(root, rows, env):
    root.mkdir()
    subprocess.run(["git", "init", "-q"], cwd=root, env=env, check=True)
    record = HOLD["record"]
    for i, row in enumerate(rows):
        meta = {}
        if "prior" in row:
            old = obsolete_id(row)
            record(root, old, row["title"], row["prior"])
            meta["supersedes"] = [old]
        record(root, row["id"], row["title"], row["body"], **meta)
        for j, (title, body) in enumerate(row["neighbours"]):
            kind = ("int", "dec", "les", "con")[(2 * i + j) % 4]
            record(root, f"{kind}-5{2*i+j:05}", title, body)


def evaluate(binary, model, data, split, include_review):
    answers, negatives = [], []
    report = dict(split=split, model=model, manifest=FROZEN, commit=data["source"])
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        env = HOLD["environment"](work / "home", model)
        for source in ("public", "fixtures"):
            root = work / source
            rows = [r for r in data[source] if r["split"] == split]
            if source == "public":
                BENCH["clone_corpus"](str(HERE.parent), data["source"], str(root))
            else:
                fixture(root, rows, env)
            BENCH["set_model"](str(root / "ktesio.toml"), model)

            def call(*args):
                return json.loads(subprocess.check_output([binary, *args, "--json"], cwd=root, env=env))

            def search(query):
                return [r["id"] for r in call("recall", "--text", query, "--limit", "10")["records"]]

            HOLD["guard_model"](model, call("sync").get("embeddings"))
            questions = [(q, [r["id"]]) for r in rows for q in r["queries"]]
            _, lost = BENCH["targets"](root, {"recall": questions, "pack": []})
            if lost:
                raise ValueError(lost)
            if source == "public" and include_review:
                original = load("bench-recall.json", ORIGINAL)
                active, lost = BENCH["targets"](root, original)
                if lost:
                    raise ValueError(lost)
                report["original"] = reviewed([(search(q), ids) for q, ids in active["recall"]],
                                              data["review"])
            for row in rows:
                rid = row["id"]
                for q in row["queries"]:
                    ids = search(q)
                    answers.append(dict(source=source, family=row["family"], kind=rid[:3],
                                        query=q, expected=rid, rank=accepted(ids, [rid]), top=ids))
                if "obsolete" in row:
                    ids = search(row["obsolete"])
                    negatives.append(dict(family=row["family"], query=row["obsolete"],
                                          stale=obsolete_id(row) in ids, current=accepted(ids, [rid]),
                                          top=ids))
    report.update(answers=answers, negatives=negatives, total=summary(answers),
                  stale=sum(r["stale"] for r in negatives))
    for group in ("kind", "source"):
        report[group] = {k: summary([r for r in answers if r[group] == k])
                         for k in sorted({r[group] for r in answers})}
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--model", default="minishlab/potion-base-8M")
    parser.add_argument("--final", action="store_true", help="open sealed families for final evaluation")
    parser.add_argument("--review", action="store_true", help="also score the reviewed alternatives")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    data = load("recall_eval.json", FROZEN)
    validate(data)
    if args.output.exists():
        parser.error("choose a new output file")
    report = evaluate(args.binary.resolve(), args.model, data,
                      "sealed" if args.final else "dev", args.review)
    with args.output.open("x", encoding="utf-8") as out:
        json.dump(report, out, indent=2)
        out.write("\n")
    print(json.dumps({k: v for k, v in report.items() if k not in ("answers", "negatives")}))
    return int(bool(report["stale"]))


if __name__ == "__main__":
    raise SystemExit(main())
