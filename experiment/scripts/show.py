"""show.py <results.jsonl>...: counts of accepted and refused, and the outputs side by side with -v."""
import json, sys, collections
names = [a for a in sys.argv[1:] if a != "-v"]
runs = {n: [json.loads(l) for l in open(n)][1:] for n in names}
for n, rows in runs.items():
    s = [r["seconds"] for r in rows if "seconds" in r]
    print(n, dict(collections.Counter(r["result"] for r in rows)), f"mean {sum(s)/len(s):.2f} s",
          "first try", sum(len(r.get("tries", [])) == 1 and "spanish" in r for r in rows))
if "-v" in sys.argv:
    for rows in zip(*runs.values()):
        if len({r.get("spanish") for r in rows}) == 1 and len(rows) > 1: continue
        print("\n" + rows[0]["source"])
        for r in rows: print("  ", r.get("spanish") or r["result"] + (": " + str(r["tries"][-1]["raw"]) if "tries" in r else ""))
