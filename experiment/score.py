# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy==2.3.5"]
# ///
"""Score the output of run.sh against the expected text and values.

Columns: clinical values, wrong numbers, wrong text (such as TID read as TIO), wrong units, missing
values, wrong and missing drug names and other values, character errors, lab rows kept together in
the engine's own order, and pieces of text with digits that match no line of the page.

uv run experiment/score.py <image folder> <output folder> [--errors] <config>...

The known transform of each image places every word on its expected line, so a value counts as wrong
only when the engine misread it, not when the engine put it in the wrong order. Order is scored apart.
"""

import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

CLINICAL = {"dose", "frequency", "date", "time", "duration", "relative_date", "measurement", "vital_sign", "lab_value", "unit", "reference_range", "flag"}
SAME = str.maketrans({"º": "°", "–": "-", "—": "-", "‐": "-", "‑": "-", "−": "-", "’": "'", "‘": "'", "“": '"', "”": '"', "＜": "<", "＞": ">"})


def align(expected, read):
    """Edit distance, and the index in `read` of each expected character, or None."""
    n, m = len(expected), len(read)
    cost = [list(range(m + 1))] + [[i] + [0] * m for i in range(1, n + 1)]
    for i in range(1, n + 1):
        row, above, char = cost[i], cost[i - 1], expected[i - 1]
        for j in range(1, m + 1):
            row[j] = min(above[j - 1] + (char != read[j - 1]), above[j] + 1, row[j - 1] + 1)
    found, i, j = [None] * n, n, m
    while i and j:
        if cost[i][j] == cost[i - 1][j - 1] + (expected[i - 1] != read[j - 1]):
            found[i - 1] = j - 1
            i, j = i - 1, j - 1
        elif cost[i][j] == cost[i - 1][j] + 1:
            i -= 1
        else:
            j -= 1
    return cost[n][m], found


def squeeze(text):
    """Remove spaces, except between two digits, where a lost space changes the number."""
    return re.sub(r"(?<!\d)\s+|\s+(?!\d)", "", text)


def number(text):
    return re.sub(r"[^\d.,/<>:%^-]", "", squeeze(text))


def read_value(value, found, line):
    """The text that the engine read in place of a value, and its span."""
    spots = [spot for spot in found[value["start"] : value["start"] + len(value["text"])] if spot is not None]
    if not spots:
        return "", (0, 0)
    first, last, used = min(spots), max(spots) + 1, {spot for spot in found if spot is not None}
    # Include extra characters that touch the value, such as the "2" in "25 mg" for "5 mg".
    while first and not line[first - 1].isspace() and first - 1 not in used:
        first -= 1
    while last < len(line) and not line[last].isspace() and last not in used:
        last += 1
    return line[first:last], (first, last)


N = r"(\d{1,3}(,\d{3})+|\d+)(\.\d+)?"
AMOUNT = rf"({N}|\d+ \d/\d|\d/\d)"
SHAPES = {
    "date": r"\d\d/\d\d/\d{4}",
    "time": r"\d\d:\d\d( [AP]M)?",
    "lab_value": rf"[<>]?{N}",
    "reference_range": rf"({N}-{N}|[<>]{N})",
    "flag": r"[HL]",
    "frequency": r"(QD|[BTQ]ID|QHS|Q\d+H|every \d+ hours|once daily|twice a day|once a week|every \d+ hours as needed)",
}


def believable(value, read):
    """Whether a wrong value still looks like a real one, such as 34 for 3.4, so that no format check
    can notice it. 06/0l/2024 does not count."""
    read = read.strip(" .;:()")
    if value["kind"] == "unit" or squeeze(read) == squeeze(value["text"]):
        return False
    words = re.escape(re.sub(r"^[\d.,/ ]+(to \d+ )?", "", value["text"]))
    shape = SHAPES.get(value["kind"], rf"{AMOUNT}( to \d+)? ?{words}")
    return re.fullmatch(shape, read) is not None


def score_image(image, items, lines):
    matrix = np.array(image["to_page"])
    rows, stray = defaultdict(list), 0
    for order, item in enumerate(items):
        text = item["text"].translate(SAME).strip()
        if not text:
            continue
        points = np.c_[np.array(item["box"], float), np.ones(4)] @ matrix.T
        points = points[:, :2] / points[:, 2:]
        middle = points[:, 1].mean() - 3.5
        nearest = min(range(len(lines)), key=lambda i: abs(lines[i]["y"] - middle))
        if abs(lines[nearest]["y"] - middle) > 9:
            stray += bool(re.search(r"\d", text))
            continue
        rows[nearest].append((points[:, 0].min(), order, text, item["confidence"] or 0.0))

    values, distance, length, table = [], 0, 0, []
    for i, line in enumerate(lines):
        row = sorted(rows[i])
        read, confidence = "", []
        for _, _, text, sure in row:
            if read:
                read, confidence = read + " ", confidence + [1.0]
            read, confidence = read + text, confidence + [sure] * len(text)
        _, found = align(line["text"], read)
        plain = line["text"].replace(" ", "")
        distance += align(plain, read.replace(" ", ""))[0]
        length += len(plain)
        for value in line["values"]:
            got, (first, last) = read_value(value, found, read)
            if squeeze(got) == squeeze(value["text"]):
                outcome = "right"
            elif not re.search(r"[\w%<>]", got):
                outcome = "missing"
            elif number(got) != number(value["text"]):
                outcome = "wrong number"
            else:
                outcome = "wrong text"
            values.append({"kind": value["kind"], "expected": value["text"], "read": got, "outcome": outcome, "believable": outcome.startswith("wrong") and believable(value, got), "confidence": min(confidence[first:last], default=0.0)})
        if any(value["kind"] == "lab_value" for value in line["values"]):
            orders = [order for _, order, _, _ in row]
            table.append(bool(orders) and orders == list(range(orders[0], orders[0] + len(orders))))
    return values, distance, length, table, stray


def flags(values):
    """How many wrong values a confidence limit would flag if it also flagged 5% of right values."""
    right = sorted(v["confidence"] for v in values if v["outcome"] == "right")
    wrong = [v["confidence"] for v in values if v["outcome"].startswith("wrong")]
    limit = right[int(len(right) * 0.05)]
    return limit, sum(c < limit for c in wrong), len(wrong), sum(c >= 0.9 for c in wrong)


def summary(config, results, images, chosen):
    """One row of the table, for the images that `chosen` accepts."""
    keep = [r for r in results if chosen(images[r["image"]])]
    clinical = [v for r in keep for v in r["values"] if v["kind"] in CLINICAL]
    other = [v for r in keep for v in r["values"] if v["kind"] not in CLINICAL]
    # A misread unit such as 10^3/uL has digits too, so units get their own column.
    count = Counter("wrong unit" if v["kind"] == "unit" and v["outcome"].startswith("wrong") else v["outcome"] for v in clinical)
    rest = Counter(v["outcome"] for v in other)
    table = [row for r in keep for row in r["table"]]
    error = 100 * sum(r["distance"] for r in keep) / sum(r["length"] for r in keep)
    return (
        f"{config:22} {len(clinical):6} {count['wrong number']:6} {count['wrong text']:6} {count['wrong unit']:6} {count['missing']:7}"
        f" {rest['wrong number'] + rest['wrong text']:7}/{rest['missing']:<4} {error:6.2f}% {100 * sum(table) / max(len(table), 1):5.0f}% {sum(r['stray'] for r in keep):6}"
    )


def main():
    args = [a for a in sys.argv[1:] if a != "--errors"]
    folder, output, configs = Path(args[0]), Path(args[1]), args[2:]
    truth, images = json.loads((folder / "truth.json").read_text()), json.loads((folder / "images.json").read_text())
    results = {}
    for config in configs:
        results[config] = []
        for raw in (output / f"{config}.jsonl").read_text().splitlines():
            page = json.loads(raw)
            name = Path(page["image"]).name
            values, distance, length, table, stray = score_image(images[name], page["items"], truth[images[name]["page"]])
            results[config].append({"image": name, "values": values, "distance": distance, "length": length, "table": table, "stray": stray, "seconds": page["seconds"]})
        assert len(results[config]) == len(images), config

    head = f"{'':22} {'values':>6} {'number':>6} {'text':>6} {'unit':>6} {'missing':>7} {'other w/m':>12} {'chars':>7} {'rows':>6} {'stray':>6}"
    groups = [("All images", lambda i: True), ("Fixtures only", lambda i: not i["page"].startswith("random")), ("Random pages only", lambda i: i["page"].startswith("random"))]
    groups += [(effect, lambda i, e=effect: i["effect"] == e) for effect in dict.fromkeys(i["effect"] for i in images.values())]
    groups += [(f"photo at an angle, level {n}", lambda i, n=n: i["effect"].startswith("photo") and i["level"] == n) for n in (1, 2, 3)]
    for title, chosen in groups:
        print(f"\n{title}\n{head}")
        for config in configs:
            print(summary(config, results[config], images, chosen))

    print("\nConfidence: would a limit that also flags 5% of the right clinical values flag the wrong ones?")
    for config in configs:
        limit, caught, wrong, sure = flags([v for r in results[config] for v in r["values"] if v["kind"] in CLINICAL])
        print(f"{config:22} limit {limit:.3f}  flagged {caught} of {wrong} wrong values, {sure} wrong values had a confidence of 0.9 or more")

    print("\nWrong clinical values that still look real, such as 34 for 3.4: all, fixtures only, confidence of 0.9 or more, below the limit above, H and L swapped")
    for config in configs:
        limit = flags([v for r in results[config] for v in r["values"] if v["kind"] in CLINICAL])[0]
        real = [(r["image"], v) for r in results[config] for v in r["values"] if v["kind"] in CLINICAL and v["believable"]]
        print(f"{config:22} {len(real):4} {sum(not i.startswith('random') for i, _ in real):4} {sum(v['confidence'] >= 0.9 for _, v in real):4} {sum(v['confidence'] < limit for _, v in real):4} {sum(v['kind'] == 'flag' for _, v in real):4}")

    print("\nSeconds of OCR for each image, median and slowest (other work ran at the same time)")
    for config in configs:
        seconds = sorted(r["seconds"] for r in results[config])
        print(f"{config:22} {seconds[len(seconds) // 2]:.2f} {seconds[-1]:.2f}")

    if "--errors" in sys.argv:
        for config in configs:
            wrong = [(r["image"], v) for r in results[config] for v in r["values"] if v["outcome"].startswith("wrong")]
            print(f"\n{config}: every wrong value (! still looks real)")
            for image, v in wrong:
                print(f"  {v['confidence']:.2f} {'!' if v['believable'] else ' '} {v['expected']!r} read as {v['read']!r}  ({v['kind']}, {image.removesuffix('.png')})")


main()
