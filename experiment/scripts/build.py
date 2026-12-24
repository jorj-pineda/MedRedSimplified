"""Builds blind.tsv, key/key.tsv, and side-by-side.md from the test runs.

The random IDs come from the system, not from a seed, so the order cannot be guessed. Run it once.
"""
import json, pathlib, secrets, sys
root = pathlib.Path(__file__).resolve().parent.parent
SETUPS = {"A": "a", "B": "b", "C": "c", "D": "d", "B, seed 2": "b-seed2", "C, seed 2": "c-seed2"}
if (root / "key/key.tsv").exists() and "--again" not in sys.argv:
    sys.exit("key.tsv exists. A new run changes every ID.")
runs = {}
for name, file in SETUPS.items():
    path = root / f"results/test/{file}.jsonl"
    runs[name] = [json.loads(line) for line in open(path)][1:]

merged = {}
for name, rows in runs.items():
    for row in rows:
        if "spanish" in row:
            merged.setdefault((row["id"], row["source"], row["spanish"]), []).append(name)
items = list(merged.items())
secrets.SystemRandom().shuffle(items)
ids = set()
while len(ids) < len(items):
    ids.add(secrets.token_hex(3))
ids = list(ids)
(root / "key").mkdir(exist_ok=True)
with open(root / "blind.tsv", "w") as blind, open(root / "key/key.tsv", "w") as key:
    blind.write("id\tenglish\tspanish\n")
    key.write("id\tsegment\tsetups\n")
    for id, ((segment, english, spanish), names) in zip(ids, items):
        blind.write(f"{id}\t{english}\t{spanish}\n")
        key.write(f"{id}\t{segment}\t{'; '.join(names)}\n")

def cell(row):
    if "spanish" in row:
        text = row["spanish"]
    else:
        text = f"_English shown: {row['result']}_"
    return text.replace("|", "\\|").replace(" • ", "<br>• ")
main = ["A", "B", "C", "D"]
with open(root / "side-by-side.md", "w") as out:
    out.write("# Side by side\n\nAll text is invented. \"English shown\" means that the checks refused both tries, "
              "so the app would show the English.\n\nA: Qwen Q4_K_M, current prompt. B: Qwen Q4_K_M, new prompt. "
              "C: Gemma 4 E4B, new prompt. D: Qwen Q8_0, new prompt. The runs with a second seed are not here.\n")
    titles = {"ordinary": "Ordinary sentences", "lab": "Lab report lines", "warning": "Warning lists"}
    kind = None
    for rows in zip(*(runs[name] for name in main)):
        if rows[0]["kind"] != kind:
            kind = rows[0]["kind"]
            out.write(f"\n## {titles[kind]}\n\n| # | English | A | B | C | D |\n|---|---|---|---|---|---|\n")
        english = rows[0]["source"].replace(" • ", "<br>• ")
        out.write(f"| {rows[0]['id']} | {english} | " + " | ".join(cell(row) for row in rows) + " |\n")
print(len(items), "blind rows")
