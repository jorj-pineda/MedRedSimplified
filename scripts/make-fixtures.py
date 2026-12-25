# /// script
# requires-python = ">=3.10"
# dependencies = ["reportlab==5.2.0", "pypdfium2==4.30.0", "numpy==2.2.6", "pillow==13.0.0"]
# ///
"""Write the synthetic test documents in tests/fixtures/.

Run from the repository root: uv run scripts/make-fixtures.py

Each document is written once, below, with its values marked as {kind|text}.
The PDF, the expected text, and the expected values all come from that source.
The fake scans in tests/fixtures/scans/ are drawn from the PDFs.
Every name, date, and result is invented. Never add text from a real document.
"""

import json
import re
from itertools import groupby
from pathlib import Path

import numpy as np
import pypdfium2 as pdfium
from PIL import Image
from reportlab.lib.pagesizes import letter
from reportlab.pdfgen.canvas import Canvas

OUTPUT = Path("tests/fixtures")
MARK = re.compile(r"\{(\w+)\|([^}]*)\}")
NEGATION = re.compile(r"\b(not|no|never|unless|without|avoid)\b", re.IGNORECASE)
LEFT, TOP, BOTTOM = 54, 740, 54
STYLES = {"title": ("Helvetica-Bold", 15, 24), "heading": ("Helvetica-Bold", 11, 22), "body": ("Helvetica", 10, 15)}
TABLE_COLUMNS = (LEFT, 230, 300, 345, 445)
PAGE_BREAK = "page break"


def title(text):
    return {"style": "title", "cells": [text]}


def heading(text):
    return {"style": "heading", "cells": [text]}


def body(text):
    return {"style": "body", "cells": [text]}


def item(category, *lines):
    """One checklist item. Several lines form one item that wraps on the page."""
    return [{"style": "body", "cells": [line], "category": category if i == 0 else None, "continues": i > 0} for i, line in enumerate(lines)]


def result(test, value, flag, unit, reference_range):
    return {
        "style": "body",
        "cells": [f"{{test_name|{test}}}", f"{{lab_value|{value}}}", f"{{flag|{flag}}}" if flag else "", f"{{unit|{unit}}}", f"{{reference_range|{reference_range}}}"],
        "result": {"test": test, "value": value, "flag": flag, "unit": unit, "reference_range": reference_range},
    }


DISCHARGE_SUMMARY = [
    body("Synthetic test document. The patient and all details are invented."),
    title("Example Valley Hospital: Discharge Summary"),
    body("Patient: Jane Doe    DOB: {date|02/05/1958}    MRN: {identifier|TEST-0001}"),
    body("Admitted: {date|03/04/2026}    Discharged: {date|03/07/2026}"),
    heading("Reason for your stay"),
    body("Community-acquired pneumonia. History of atrial fibrillation (AF) and restless legs syndrome."),
    body("At discharge: BP {vital_sign|128/76 mmHg}, HR {vital_sign|72 bpm}, {test_name|SpO2} {vital_sign|96%} on room air."),
    heading("Medications"),
    *item("medication", "NEW: {drug|Amoxicillin} {dose|500 mg} capsule. Take {dose|1 capsule} PO {frequency|TID} for {duration|7 days}."),
    *item("medication", "CHANGED: {drug|Metoprolol tartrate} {dose|25 mg} tablet. Take {dose|1/2 tablet} ({dose|12.5 mg}) PO {frequency|BID}."),
    *item("medication", "CONTINUE: {drug|Apixaban} {dose|5 mg} tablet. Take {dose|1 tablet} PO {frequency|BID}."),
    *item(
        "precaution",
        "{negation|Do not} stop taking {drug|apixaban} {negation|unless} your doctor tells you to. Stopping it",
        "suddenly can raise your risk of a stroke.",
    ),
    *item("medication", "CONTINUE: {drug|Digoxin} {dose|0.125 mg} tablet. Take {dose|1 tablet} by mouth {frequency|once daily}."),
    *item("medication", "CONTINUE: {drug|Ropinirole} {dose|0.5 mg} tablet. Take {dose|1 tablet} PO {frequency|QHS}."),
    *item("medication", "AS NEEDED: {drug|Acetaminophen} {dose|500 mg} tablet. Take {dose|1 tablet} {frequency|every 6 hours as needed} for pain."),
    *item("precaution", "{negation|Do not} take more than {dose|3,000 mg} of {drug|acetaminophen} in {duration|24 hours}."),
    *item("medication", "STOP: {drug|Ibuprofen} {dose|200 mg}. It can cause bleeding when taken with {drug|apixaban}."),
    heading("Follow-up"),
    *item("appointment", "Dr. Alex Sample, primary care: {date|03/16/2026} at {time|10:30 AM}. Phone: {phone|555-0142}."),
    *item("appointment", "Repeat chest X-ray in {relative_date|6 weeks}."),
    *item("appointment", "Blood test for potassium in {relative_date|2 weeks}. {negation|No} fasting is needed."),
    PAGE_BREAK,
    heading("Activity"),
    *item("restriction", "{negation|Do not} lift more than {measurement|10 lb} for {duration|1 week}."),
    *item("restriction", "{negation|Do not} drive for {duration|48 hours}."),
    *item("restriction", "Walk for {duration|10 to 15 minutes}, {frequency|twice a day}, as you are able."),
    heading("Call your doctor if you have"),
    *item("warning_sign", "A temperature of {measurement|100.4\u00b0F} ({measurement|38.0\u00b0C}) or higher."),
    *item("warning_sign", "A cough that is {negation|not} better after {duration|3 days}."),
    *item("warning_sign", "Black stools, or bleeding that does {negation|not} stop after {duration|10 minutes}."),
    heading("Call {phone|911} if you have"),
    *item("warning_sign", "Chest pain, severe trouble breathing, or sudden weakness on one side."),
]

LAB_REPORT = [
    body("Synthetic test document. The patient and all details are invented."),
    title("Example Valley Laboratory: Final Report"),
    body("Patient: Jane Doe    DOB: {date|02/05/1958}    MRN: {identifier|TEST-0001}"),
    body("Collected: {date|03/04/2026} {time|06:15}    Reported: {date|03/04/2026} {time|09:40}"),
    heading("Complete blood count"),
    {"style": "body", "cells": ["Test", "Result", "Flag", "Units", "Reference range"]},
    result("WBC", "11.8", "H", "10^3/uL", "4.0-11.0"),
    result("RBC", "4.21", None, "10^6/uL", "3.80-5.10"),
    result("Hemoglobin", "11.6", "L", "g/dL", "12.0-15.5"),
    result("Hematocrit", "35.2", "L", "%", "36.0-46.0"),
    result("MCV", "83.6", None, "fL", "80.0-100.0"),
    result("Platelets", "245", None, "10^3/uL", "150-400"),
    heading("Basic metabolic panel"),
    {"style": "body", "cells": ["Test", "Result", "Flag", "Units", "Reference range"]},
    result("Glucose", "104", "H", "mg/dL", "70-99"),
    result("Sodium", "139", None, "mmol/L", "135-145"),
    result("Potassium", "3.4", "L", "mmol/L", "3.5-5.1"),
    result("Chloride", "102", None, "mmol/L", "98-107"),
    result("CO2", "25", None, "mmol/L", "22-29"),
    result("BUN", "18", None, "mg/dL", "7-20"),
    result("Creatinine", "0.90", None, "mg/dL", "0.50-1.10"),
    result("Calcium", "9.2", None, "mg/dL", "8.5-10.2"),
    result("eGFR", ">60", None, "mL/min/1.73 m2", ">59"),
    heading("Other"),
    {"style": "body", "cells": ["Test", "Result", "Flag", "Units", "Reference range"]},
    result("Troponin I", "<0.01", None, "ng/mL", "<0.04"),
    heading("Key"),
    body("H = above the reference range. L = below the reference range."),
]

# The next three documents hold layouts that a reader can get wrong. The expected text is what a person reads on the page.
LAB_COLUMNS = [
    body("Synthetic test document. The patient and all details are invented."),
    title("Example Valley Laboratory: Lipid and Thyroid Report"),
    body("Patient: Jane Doe    Collected: {date|03/04/2026}"),
    heading("Results"),
    {"style": "body", "cells": ["Test", "Result", "Flag", "Units", "Reference range"]},
    result("Total cholesterol", "212", "H", "mg/dL", "<200"),
    result("HDL cholesterol", "48", None, "mg/dL", ">39"),
    result("LDL cholesterol", "131", "H", "mg/dL", "<100"),
    result("Triglycerides", "145", None, "mg/dL", "<150"),
    result("TSH", "0.21", "L", "uIU/mL", "0.40-4.50"),
    result("Free T4", "1.4", None, "ng/dL", "0.8-1.8"),
    heading("Key"),
    body("H = above the reference range. L = below the reference range."),
]

RAISED_FRACTIONS = [
    body("Synthetic test document. The patient and all details are invented."),
    title("Example Valley Hospital: Medicine Changes"),
    # Small raised and lowered digits around a slash.
    {**body("{drug|Metoprolol tartrate} {dose|25 mg}: take {dose|1/2 tablet} {frequency|twice a day}."), "fraction": "raised"},
    # The same, right after a whole number. The page shows one and a half, not eleven halves.
    {**body("{drug|Warfarin} {dose|5 mg}: take {dose|1 1/2 tablets} {frequency|every evening}."), "fraction": "raised"},
    # One digit above a drawn bar and one below it. The PDF holds no slash.
    {**body("{drug|Furosemide} {dose|40 mg}: take {dose|1/2 tablet} {frequency|every morning}."), "fraction": "stacked"},
    # One character that holds the whole fraction.
    body("{drug|Levothyroxine} {dose|50 mcg}: take {dose|1\u00bd tablets} {frequency|every morning}."),
    body("Call the clinic if you have questions."),
]

FORM_FIELDS = [
    body("Synthetic test document. The patient and all details are invented."),
    title("Example Valley Clinic: Going Home Form"),
    {**body("Medicine: {drug|Lisinopril}"), "field": "text"},
    {**body("How much: {dose|10 mg}"), "field": "text"},
    {**body("How often: {frequency|once daily}"), "field": "text"},
    {**body("Next visit: {date|04/15/2026}"), "field": "text"},
    heading("Your doctor checked the boxes that apply to you"),
    {**body("☑ {negation|Do not} drive for {duration|48 hours}."), "field": "checked"},
    {**body("☐ Stay in bed for {duration|3 days}."), "field": "unchecked"},
]


def plain(text):
    return MARK.sub(lambda match: match[2], text)


def check_marks(cell):
    """Stop when a number or a negation has no mark, so that the expected values stay complete."""
    rest = MARK.sub("", cell)
    if re.search(r"\d", rest) or NEGATION.search(rest):
        raise SystemExit(f"Unmarked number or negation: {cell}")


def draw_row(canvas, row):
    canvas.setFont(row["font"], row["size"])
    for x, cell in row["cells"]:
        canvas.drawString(x, row["y"], plain(cell))


def draw_rows(canvas, rows):
    for row in rows:
        draw_row(canvas, row)


def draw_tables_by_column(canvas, rows):
    """Draw every cell of one table column before the next column.

    The later columns stand a little lower, as they do when each cell is laid out by itself.
    """
    for is_table, group in groupby(rows, key=lambda row: len(row["cells"]) > 1):
        group = list(group)
        if is_table:
            cells = sorted(((x, row, cell) for row in group for x, cell in row["cells"]), key=lambda placed: placed[0])
            group = [{**row, "y": row["y"] - (1.5 if x > LEFT else 0), "cells": [(x, cell)]} for x, row, cell in cells]
        draw_rows(canvas, group)


def draw_fractions(canvas, rows):
    for row in rows:
        style = row["source"].get("fraction")
        if not style:
            draw_row(canvas, row)
            continue
        [(x, cell)] = row["cells"]
        y, size = row["y"], row["size"]
        small = size * 0.6

        def draw(text, x, y, size):
            canvas.setFont(row["font"], size)
            canvas.drawString(x, y, text)
            return x + canvas.stringWidth(text, row["font"], size)

        # The space before a fraction is not drawn, because the raised digit already sets it apart.
        for part in re.split(r"(?:(?<=\d) )?(\d/\d)", plain(cell)):
            if not re.fullmatch(r"\d/\d", part):
                x = draw(part, x, y, size)
            elif style == "raised":
                x = draw(part[0], x, y + size * 0.35, small)
                x = draw("/", x, y, size)
                x = draw(part[2], x, y, small)
            else:
                draw(part[0], x, y + size * 0.45, small)
                end = draw(part[2], x, y - size * 0.2, small)
                canvas.setLineWidth(0.5)
                canvas.line(x, y + size * 0.33, end, y + size * 0.33)
                x = end


def draw_form(canvas, rows):
    """Put the value in a form field, or draw a check box before the text."""
    form = canvas.acroForm
    for number, row in enumerate(rows):
        kind = row["source"].get("field")
        if not kind:
            draw_row(canvas, row)
            continue
        [(x, cell)] = row["cells"]
        name, y = f"field{number}", row["y"]
        if kind == "text":
            label, value = cell[: cell.index("{")], plain(cell[cell.index("{") :])
            draw_row(canvas, {**row, "cells": [(x, label)]})
            form.textfield(name=name, value=value, x=130, y=y - 3, width=150, height=14, fontName="Helvetica", fontSize=10, borderWidth=0.5)
        else:
            form.checkbox(name=name, checked=kind == "checked", x=x, y=y - 2, size=11, buttonStyle="cross", borderWidth=0.5)
            draw_row(canvas, {**row, "cells": [(x + 18, cell[2:])]})


def write_document(name, date_order, source, draw=draw_rows):
    canvas = Canvas(str(OUTPUT / f"{name}.pdf"), pagesize=letter, invariant=1)
    canvas.setTitle(f"Synthetic test document: {name}")
    lines, values, checklist, results = [], [], [], []
    page, y = 1, TOP
    rows = []

    for row in source:
        if row == PAGE_BREAK:
            draw(canvas, rows)
            rows = []
            canvas.showPage()
            page, y = page + 1, TOP
            continue

        font, size, height = STYLES[row["style"]]
        y -= height
        if y < BOTTOM:
            raise SystemExit(f"{name}: page {page} is too long")

        cells = row["cells"]
        columns = TABLE_COLUMNS if len(cells) > 1 else (LEFT,)
        number, text = len(lines) + 1, ""
        rows.append({"font": font, "size": size, "y": y, "cells": [], "source": row})
        for x, cell in zip(columns, cells, strict=True):
            if not cell:
                continue
            check_marks(cell)
            if x + canvas.stringWidth(plain(cell), font, size) > letter[0] - LEFT:
                raise SystemExit(f"{name}: line is too wide: {cell}")
            rows[-1]["cells"].append((x, cell))
            text += " " if text else ""
            for match in MARK.finditer(cell):
                start = len(text) + len(plain(cell[: match.start()]))
                values.append({"kind": match[1], "text": match[2], "page": page, "line": number, "start": start})
            text += plain(cell)
        lines.append(text)

        if row.get("category"):
            checklist.append({"category": row["category"], "lines": [number]})
        elif row.get("continues"):
            checklist[-1]["lines"].append(number)
        if "result" in row:
            results.append({**row["result"], "line": number})

    draw(canvas, rows)
    canvas.save()
    expected = {"date_order": date_order, "values": values, "checklist": checklist, "lab_results": results}
    (OUTPUT / f"{name}.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    (OUTPUT / f"{name}.json").write_text(json.dumps(expected, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: {page} page(s), {len(lines)} lines, {len(values)} values, {len(checklist)} checklist items, {len(results)} lab results")


def save_scan(name, page):
    """Save with 16 shades of gray, to keep the files small."""
    pixels = np.asarray(page, dtype=np.float32)
    shades = Image.fromarray((np.clip(pixels, 0, 255) / 17).round().astype(np.uint8))
    shades.putpalette([shade * 17 for shade in range(16) for _ in range(3)])
    shades.save(OUTPUT / "scans" / f"{name}.png", bits=4, optimize=True)


def write_scans(name):
    """Draw each page of a PDF at 150 dots per inch: clean, tilted by 3 degrees, and with noise."""
    for number, page in enumerate(pdfium.PdfDocument(OUTPUT / f"{name}.pdf"), start=1):
        clean = page.render(scale=150 / 72, grayscale=True).to_pil().convert("L")
        save_scan(f"{name}-{number}-clean", clean)
        save_scan(f"{name}-{number}-tilted", clean.rotate(3, Image.Resampling.BICUBIC, fillcolor=255))
        noise = np.random.default_rng(number).normal(0, 20, (clean.height, clean.width))
        save_scan(f"{name}-{number}-noisy", np.asarray(clean) + noise)


(OUTPUT / "scans").mkdir(parents=True, exist_ok=True)
# 03/16/2026 can only be month first, so it settles the order of every date in the discharge summary.
write_document("discharge-summary", "month_first", DISCHARGE_SUMMARY)
write_document("lab-report", "ambiguous", LAB_REPORT)
write_scans("discharge-summary")
write_scans("lab-report")
save_scan("blank", np.full((1650, 1275), 255))
write_document("lab-columns", "ambiguous", LAB_COLUMNS, draw_tables_by_column)
write_document("raised-fractions", "none", RAISED_FRACTIONS, draw_fractions)
# 04/15/2026 can only be month first.
write_document("form-fields", "month_first", FORM_FIELDS, draw_form)
