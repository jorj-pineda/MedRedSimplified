"""Counts for the report. Judges no meaning."""
import collections, glob, json, re, statistics as st
load = lambda p: [json.loads(l) for l in open(p)]
runs = {s: load(f"results/test/{s}.jsonl") for s in ["a","b","c","d","b-seed2","c-seed2"]}
for s, r in runs.items():
    head, rows = r[0], r[1:]
    t = [x["seconds"] for x in rows]
    print("\n", s, dict(collections.Counter(x["result"] for x in rows)), "first try", sum(len(x["tries"])==1 and "spanish" in x for x in rows),
          f"mean {st.mean(t):.2f} median {st.median(t):.2f} max {max(t):.1f} load {head['load_seconds']:.1f}")
    for k in ("ordinary","lab","warning"):
        k_rows=[x for x in rows if x["kind"]==k]; print("  ",k,sum("spanish" in x for x in k_rows),"/",len(k_rows), "%.1f s"%st.mean(x["seconds"] for x in k_rows), collections.Counter(x["result"] for x in k_rows if "spanish" not in x))
    w=[x for x in rows if x["kind"]=="warning"]
    items=lambda x:x.count("•")
    print("   lists with a different item count:",[x["id"] for x in w if items(x["tries"][-1]["raw"] or "")!=items(x["masked"])], "refused:",[x["id"] for x in w if "spanish" not in x])
    left={}
    for x in rows:
        if "spanish" not in x: continue
        en=set(re.findall(r"[a-z]{4,}",x["masked"])); es=re.findall(r"[a-z]{4,}",x["tries"][-1]["raw"])
        same=[q for q in es if q in en]
        if same: left[x["id"]]=same
    print("   same words in both:",left)
for s in "bc":
    p,q=runs[s][1:],runs[s+"-seed2"][1:]
    print(s,"seed: retried",sum(len(x["tries"])>1 for x in p),"first try changed",sum(x["tries"][0]!=y["tries"][0] for x,y in zip(p,q)),"final text changed",[x["id"] for x,y in zip(p,q) if x.get("spanish")!=y.get("spanish")])
for f in sorted(glob.glob("results/cpu/*.jsonl")):
    r=load(f); print(f, len(r)-1, "load %.1f mean %.1f max %.1f"%(r[0]["load_seconds"],st.mean(x["seconds"] for x in r[1:]),max(x["seconds"] for x in r[1:])))
for f in sorted(glob.glob("results/check/*.jsonl")):
    r=load(f)[1:]; c=collections.Counter((re.sub(r"-.*","",x["id"]) if isinstance(x["id"],str) else "test", (x["answer"] or "").strip().lower().strip(".")) for x in r); print(f,dict(c),"mean %.2f s"%st.mean(x["seconds"] for x in r))
