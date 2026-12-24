"""check.py pairs <run.jsonl> <pairs.jsonl>       every accepted translation, for the self-check
check.py labelled <pairs.jsonl>                   the wrong and right translations from the locking tests
Both keep the placeholders, as the app would, because the model must not see values."""
import json, pathlib, re, subprocess, sys
root = pathlib.Path(__file__).resolve().parent.parent
if sys.argv[1] == "pairs":
    rows = [json.loads(line) for line in open(sys.argv[2])][1:]
    pairs = [{"id": r["id"], "masked": r["masked"], "raw": r["tries"][-1]["raw"]} for r in rows if "spanish" in r]
    out = sys.argv[3]
else:
    pairs, out = [], sys.argv[2]
    for label in ("wrong", "right"):
        lines = (root / f"../src-tauri/crates/locking/tests/{label}-translations.txt").read_text().splitlines()
        lines = [l.split(" | ") for l in lines if l.strip() and not l.startswith("#")]
        temp = pathlib.Path("/tmp/labelled.txt"); temp.write_text("\n".join(l[0] for l in lines))
        locked = subprocess.run([root / "harness/target/release/harness", "lock", temp], capture_output=True, text=True).stdout
        for n, (line, lock) in enumerate(zip(lines, locked.splitlines())):
            _, state, masked = lock.split("\t")
            if state == "ok" and len(line) == 2:
                pairs.append({"id": f"{label}-{n}", "masked": masked, "raw": line[1].strip()})
with open(out, "w") as f:
    for p in pairs: f.write(json.dumps(p, ensure_ascii=False) + "\n")
print(len(pairs))
