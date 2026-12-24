# /// script
# requires-python = ">=3.11"
# dependencies = ["reportlab==5.2.0", "pypdfium2==4.30.0", "numpy==2.2.6", "opencv-python-headless==4.12.0.88"]
# ///
"""Make fake scans and phone photos, with the expected text and values of each.

uv run experiment/make-images.py <output folder>

The pages are the two fixtures, plus three pages of random values in other fonts. All text is
invented. The random numbers come from a fixed seed, so every run writes the same images.

truth.json holds, for each page, the expected lines with their place on the page in points and their
values. images.json holds, for each image, the transform from image pixels back to page points.
"""

import json
import random
import sys
import zlib
from pathlib import Path

import cv2
import numpy as np
import pypdfium2 as pdfium
from reportlab.lib.pagesizes import letter
from reportlab.pdfgen.canvas import Canvas

FIXTURES = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
WIDTH, HEIGHT = letter
DRUGS = ["Lisinopril", "Warfarin", "Levothyroxine", "Furosemide", "Prednisone", "Metformin", "Gabapentin", "Digoxin", "Colchicine", "Glipizide"]
DOSES = ["0.5 mg", "0.05 mg", "0.125 mg", "1.25 mg", "2.5 mg", "7.5 mg", "12.5 mg", "37.5 mg", "10 mg", "100 mg", "1,000 mg", "88 mcg", "137 mcg", "0.6 mg", "15 mL", "6 units"]
TIMES = ["QD", "BID", "TID", "QID", "QHS", "Q6H", "Q8H", "every 4 hours", "every 12 hours", "once daily", "twice a day", "once a week"]
TESTS = [("Glucose", "mg/dL", 0, 60, 400), ("Potassium", "mmol/L", 1, 2, 7), ("Creatinine", "mg/dL", 2, 0, 9), ("TSH", "mIU/L", 3, 0, 9), ("WBC", "10^3/uL", 1, 2, 30), ("INR", "", 1, 1, 8), ("Hemoglobin A1c", "%", 1, 4, 14), ("Sodium", "mmol/L", 0, 118, 160), ("Troponin T", "ng/mL", 3, 0, 2), ("Platelets", "10^3/uL", 0, 9, 600)]


def random_page(path, font, size, rng):
    """One page of invented medicine lines and lab rows. Returns its lines and values."""
    canvas = Canvas(str(path), pagesize=letter, invariant=1)
    canvas.setFont(font, size)
    lines, y = [], 740

    def write(cells, xs):
        """Each cell is a list of (kind or None, text) parts."""
        nonlocal y
        y -= size * 1.55
        text, values = "", []
        for x, cell in zip(xs, cells):
            whole = "".join(part for _, part in cell)
            if not whole:
                continue
            canvas.drawString(x, y, whole)
            text += " " if text else ""
            for kind, part in cell:
                if kind:
                    values.append({"kind": kind, "text": part, "start": len(text)})
                text += part
        lines.append({"text": text, "y": y, "values": values})

    write([[(None, "Synthetic test page. Every value is random.")]], [54])
    for _ in range(14):
        drug, dose, when = rng.choice(DRUGS), rng.choice(DOSES), rng.choice(TIMES)
        count = rng.choice(["1 tablet", "2 tablets", "1/2 tablet", "1 1/2 tablets", "3 tablets"])
        date = f"{rng.randint(1, 12):02}/{rng.randint(1, 28):02}/{rng.randint(2024, 2027)}"
        write([[("drug", drug), (None, " "), ("dose", dose), (None, ". Take "), ("dose", count), (None, " "), ("frequency", when), (None, " until "), ("date", date), (None, ".")]], [54])
    write([[(None, "Test")], [(None, "Result")], [(None, "Flag")], [(None, "Units")], [(None, "Reference range")]], [54, 230, 300, 345, 445])
    for _ in range(18):
        test, unit, places, low, high = rng.choice(TESTS)
        value = f"{rng.uniform(low, high):.{places}f}"
        sign = rng.choice(["", "", "", "", "<", ">"])
        a, b = sorted(rng.uniform(low, high) for _ in range(2))
        flag = rng.choice(["", "", "H", "L"])
        cells = [[("test_name", test)], [("lab_value", sign + value)], [("flag", flag)] if flag else [], [("unit", unit)] if unit else [], [("reference_range", f"{a:.{places}f}-{b:.{places}f}")]]
        write(cells, [54, 230, 300, 345, 445])
    canvas.save()
    return lines


def fixture_pages(name):
    """The pages of one fixture, with the height of each expected line read from the PDF."""
    expected = json.loads((FIXTURES / f"{name}.json").read_text())
    texts = (FIXTURES / f"{name}.txt").read_text().splitlines()
    pdf = pdfium.PdfDocument(FIXTURES / f"{name}.pdf")
    # The fixtures are drawn one line at a time from the top, so a new height is a new line.
    pages, number = [], 0
    for page in pdf:
        text = page.get_textpage()
        heights = {}
        for i in range(text.count_chars()):
            if text.get_text_range(i, 1).strip():
                _, bottom, _, _ = text.get_charbox(i, loose=True)
                heights.setdefault(round(bottom / 3), bottom)
        rows = sorted(heights.values(), reverse=True)
        rows = [y for i, y in enumerate(rows) if i == 0 or rows[i - 1] - y > 6]
        lines = []
        for y in rows:
            number += 1
            values = [{k: v[k] for k in ("kind", "text", "start")} for v in expected["values"] if v["line"] == number]
            lines.append({"text": texts[number - 1], "y": y + 3, "values": values})
        pages.append(lines)
    assert number == len(texts), (name, number, len(texts))
    return pages


def scale(dpi):
    """Page points, from the bottom left, to image pixels, from the top left."""
    s = dpi / 72
    return np.array([[s, 0, 0], [0, -s, HEIGHT * s], [0, 0, 1]])


def warp(image, matrix, size, border):
    return cv2.warpPerspective(image, matrix, size, flags=cv2.INTER_AREA, borderMode=cv2.BORDER_CONSTANT, borderValue=border)


def jpeg(image, quality):
    return cv2.imdecode(cv2.imencode(".jpg", image, [cv2.IMWRITE_JPEG_QUALITY, quality])[1], cv2.IMREAD_COLOR)


def noise(image, amount, rng):
    return np.clip(image + rng.normal(0, amount, image.shape[:2])[..., None], 0, 255).astype(np.uint8)


def light(image, dark, rng):
    """Shade the page from one side, with one soft shadow."""
    h, w = image.shape[:2]
    y, x = np.mgrid[0:h, 0:w] / max(h, w)
    angle = rng.uniform(0, 2 * np.pi)
    ramp = x * np.cos(angle) + y * np.sin(angle)
    ramp = (ramp - ramp.min()) / (ramp.max() - ramp.min())
    cx, cy = rng.uniform(0.2, 0.8, 2)
    shadow = np.exp(-(((x - cx) ** 2 + (y - cy) ** 2) / 0.03))
    return np.clip(image * (1 - dark * ramp - dark * 0.5 * shadow)[..., None], 0, 255).astype(np.uint8)


def photo(render, level, rng):
    """A photo of the page on a table, taken from an angle, about 12 megapixels."""
    page = render(300)
    h, w = page.shape[:2]
    out = (3024, 4032)
    tilt = [0.03, 0.07, 0.11][level]
    corners = np.array([[0.08, 0.08], [0.92, 0.08], [0.92, 0.92], [0.08, 0.92]]) + rng.uniform(-tilt, tilt, (4, 2)) * 0.7
    corners = (corners * out).astype(np.float32)
    matrix = cv2.getPerspectiveTransform(np.array([[0, 0], [w, 0], [w, h], [0, h]], np.float32), corners)
    image = warp(page, matrix, out, (60, 85, 110))
    image = cv2.GaussianBlur(image, (0, 0), [0.8, 1.3, 1.9][level])
    image = noise(light(image, [0.25, 0.4, 0.55][level], rng), [3, 6, 9][level], rng)
    return jpeg(image, [90, 80, 65][level]), matrix @ scale(300)


def skew(render, level, rng):
    page = render(300)
    h, w = page.shape[:2]
    matrix = np.vstack([cv2.getRotationMatrix2D((w / 2, h / 2), [1, 3, 6][level] * rng.choice([-1, 1]), 1), [0, 0, 1]])
    return warp(page, matrix, (w, h), (255, 255, 255)), matrix @ scale(300)


def faded(image, ink):
    """Print with little ink: gray text, and speckles where the toner is missing."""
    return (255 - (255 - image.astype(float)) * ink).astype(np.uint8)


# Each effect has three levels, from mild to strong. It returns an image and its transform.
EFFECTS = {
    "clean 300 dpi": lambda render, level, rng: (render(300), scale(300)),
    "clean 150 dpi": lambda render, level, rng: (render(150), scale(150)),
    "skew": skew,
    "noise": lambda render, level, rng: (noise(render(200), [20, 40, 60][level], rng), scale(200)),
    "faded print": lambda render, level, rng: (noise(faded(render(200), [0.4, 0.25, 0.15][level]), 5, rng), scale(200)),
    "blur": lambda render, level, rng: (cv2.GaussianBlur(render(200), (0, 0), [1.2, 1.8, 2.4][level]), scale(200)),
    "JPEG damage": lambda render, level, rng: (jpeg(render(150), [30, 15, 8][level]), scale(150)),
    "uneven light": lambda render, level, rng: (noise(light(render(200), [0.4, 0.55, 0.65][level], rng), 4, rng), scale(200)),
    "photo at an angle": photo,
}


def main(output):
    output.mkdir(parents=True, exist_ok=True)
    truth, sources = {}, {}
    for name in ("discharge-summary", "lab-report"):
        for i, lines in enumerate(fixture_pages(name)):
            truth[f"{name}-{i + 1}"] = lines
            sources[f"{name}-{i + 1}"] = (FIXTURES / f"{name}.pdf", i)
    for font, size in (("Helvetica", 8), ("Times-Roman", 10), ("Courier", 9)):
        name = f"random-{font.split('-')[0].lower()}"
        truth[name] = random_page(output / f"{name}.pdf", font, size, random.Random(name))
        sources[name] = (output / f"{name}.pdf", 0)

    images = {}
    for name, (path, number) in sources.items():
        page = pdfium.PdfDocument(path)[number]

        def render(dpi):
            return page.render(scale=dpi / 72).to_numpy()[..., :3].copy()

        for effect, make in EFFECTS.items():
            for level in range(1 if effect.startswith("clean") else 3):
                key = f"{name} {effect} {level + 1}".replace(" ", "_")
                rng = np.random.default_rng(zlib.crc32(key.encode()))
                image, matrix = make(render, level, rng)
                cv2.imwrite(str(output / f"{key}.png"), image, [cv2.IMWRITE_PNG_COMPRESSION, 1])
                images[f"{key}.png"] = {"page": name, "effect": effect, "level": level + 1, "to_page": np.linalg.inv(matrix).tolist()}
    (output / "truth.json").write_text(json.dumps(truth, indent=1))
    (output / "images.json").write_text(json.dumps(images, indent=1))
    print(len(images), "images,", sum(len(line["values"]) for lines in truth.values() for line in lines), "values on", len(truth), "pages")


main(Path(sys.argv[1]))
