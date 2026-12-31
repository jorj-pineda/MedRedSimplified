# /// script
# requires-python = ">=3.10"
# dependencies = ["reportlab==5.2.0", "typst==0.15.2", "pillow==13.0.0", "playwright==1.62.0"]
# ///
"""Write the invented development documents in tests/development/.

Run from the repository root: uv run scripts/make-development-documents.py
Two documents need a browser. Get it once: uvx playwright@1.62.0 install chromium-headless-shell
Two others come from Google Docs. See tests/development/README.md.

Each document is written once, below, as parts in reading order: a heading, a paragraph, or a table
row. The PDF and the expected answers both come from that source, and never from what the reader
found. ReportLab draws some of the documents and Typst the others, so that they are not all built
the same way. Every name, date, and result is invented. Never add text from a real document.

Values are marked as {kind|text}. A value belongs to the nearest medicine, test, label, heading, or
instruction of its group, first before it and then after it. {kind@owner|text} names another one.
A line break in the source is a line break on the page.
"""

import base64
import html
import io
import json
import re
import unicodedata
from dataclasses import dataclass, field
from pathlib import Path

import typst
from PIL import Image, ImageDraw, ImageFont
from playwright.sync_api import sync_playwright
from reportlab.lib.pagesizes import landscape, letter
from reportlab.lib.pdfencrypt import StandardEncryption
from reportlab.lib.utils import ImageReader
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen.canvas import Canvas

OUTPUT = Path("tests/development")
MARK = re.compile(r"\{(\w+)(?:@([^|}]*))?\|([^}]*)\}")
NEGATION = re.compile(r"\b(not|no|never|unless|without|avoid)\b", re.IGNORECASE)
OWNERS = {"medicine", "test", "label", "heading", "instruction"}
INVENTED = "Synthetic test document. The patient and all details are invented."
VERA = TTFont("Vera", "Vera.ttf")
pdfmetrics.registerFont(VERA)
pdfmetrics.registerFont(TTFont("Vera-Bold", "VeraBd.ttf"))


# The expected answers


@dataclass
class Cell:
    markup: str
    x: float = 0
    # The heading of the table column, if a blank cell in the row hides which column this is.
    column: str | None = None


@dataclass
class Part:
    """A heading, a paragraph, or a table row."""

    cells: list
    group: str | None = None
    # A sign to get help. It belongs to the last heading.
    warning: bool = False
    # "☑" or "☐" for a box before the instruction.
    box: str | None = None
    # The number of the area on the page that the reader must mark as unread, if it holds all of this
    # part or only the box.
    region: int | None = None
    box_region: int | None = None
    y: float = 0
    font: str = "Helvetica"
    size: float = 10
    leading: float = 13


def plain(markup):
    return MARK.sub(lambda match: match[3], markup)


def one_line(text):
    return " ".join(text.split())


def check_marks(markup):
    """Stop when a number or a negation has no mark, so that the expected values stay complete."""
    rest = MARK.sub("", markup)
    if re.search(r"\d", rest) or NEGATION.search(rest):
        raise SystemExit(f"Unmarked number or negation: {markup}")


class Answers:
    def __init__(self):
        self.pages = []
        self.values = []

    def page(self):
        self.pages.append({"parts": [], "unread": []})

    def unread(self, what, left, bottom, right, top):
        """Add an area in points from the bottom-left corner. Returns its number."""
        sides = {"left": left, "bottom": bottom, "right": right, "top": top}
        self.pages[-1]["unread"].append({"what": what} | {side: round(place, 1) for side, place in sides.items()})
        return len(self.pages[-1]["unread"]) - 1

    def add(self, part):
        parts = self.pages[-1]["parts"]
        number = len(parts) + 1
        place = {"page": len(self.pages), "part": number}
        # Two groups never share this name, because no source group has a slash.
        group = part.group or f"{place['page']}/{number}"
        extra = {"_group": group} | ({"region": part.region} if part.region is not None else {})
        text, found = "", []
        if part.box:
            text = f"{part.box} "
            instruction = one_line(plain(part.cells[0].markup))
            box = {"kind": "box", "text": part.box, **place, "start": 0, **extra, "_owner": instruction}
            found.append(box | ({"region": part.box_region} if part.box_region is not None else {}))
            found.append({"kind": "instruction", "text": instruction, **place, "start": 2, **extra})
        for cell in part.cells:
            if not cell.markup:
                continue
            check_marks(cell.markup)
            text += "" if not text or text.endswith(" ") else " "
            for match in MARK.finditer(cell.markup):
                before = plain(cell.markup[: match.start()])
                start = len(text) + len(before.replace("\n", " "))
                value = {"kind": match[1], "text": one_line(match[3]), **place, "start": start, **extra}
                if match[2]:
                    value["_owner"] = match[2]
                if cell.column and match[1] not in OWNERS:
                    value["column"] = cell.column
                found.append(value)
            text += plain(cell.markup).replace("\n", " ")
        if text != one_line(text):
            raise SystemExit(f"Extra space: {text}")
        if part.warning:
            found.insert(0, {"kind": "warning", "text": text, **place, "start": 0, **extra, "_owner": None})
        parts.append(text)
        self.values.extend(found)

    def owner(self, index):
        value = self.values[index]
        owners = [i for i, other in enumerate(self.values) if other["kind"] in OWNERS and i != index]
        if value["kind"] == "warning":
            return [i for i in owners if i < index and self.values[i]["kind"] == "heading"][-1]
        if "_owner" in value:
            named = [i for i in owners if self.values[i]["text"] == value["_owner"]]
            same_group = [i for i in named if self.values[i]["_group"] == value["_group"]]
            earlier = [i for i in named if i < index]
            return same_group[0] if same_group else earlier[-1]
        if value["kind"] in OWNERS:
            return None
        group = [i for i in owners if self.values[i]["_group"] == value["_group"]]
        return max((i for i in group if i < index), default=min(group, default=None))

    def write(self, name, date_order, refused=None):
        owners = [self.owner(index) for index in range(len(self.values))]
        values = []
        for value, owner in zip(self.values, owners, strict=True):
            value = {key: item for key, item in value.items() if not key.startswith("_")}
            if owner is not None:
                value |= {"of": owner, "of_text": self.values[owner]["text"]}
            values.append(value)
        rows = ",\n".join("    " + json.dumps(value, ensure_ascii=False) for value in values)
        head = json.dumps({"refused": refused, "date_order": date_order, "pages": self.pages}, indent=2, ensure_ascii=False)
        text = f'{head[:-2]},\n  "values": [\n{rows}\n  ]\n}}\n'
        json.loads(text)
        (OUTPUT / f"{name}.json").write_text(text, encoding="utf-8", newline="\n")
        print(f"{name}: {len(self.pages)} page(s), {len(values)} values")


# Drawing with ReportLab


@dataclass
class Sheet:
    """Places parts from the top of a page to the bottom, and draws them."""

    name: str
    size: tuple = letter
    font: str = "Helvetica"
    text_size: float = 10
    leading: float = 13
    encrypt: object = None
    answers: Answers = field(default_factory=Answers)

    def __post_init__(self):
        self.canvas = Canvas(str(OUTPUT / f"{self.name}.pdf"), pagesize=self.size, invariant=1, encrypt=self.encrypt)
        self.canvas.setTitle(f"Synthetic test document: {self.name}")
        self.start_page()

    def start_page(self):
        self.answers.page()
        self.parts = []
        self.y = self.size[1] - 40

    def add(self, *cells, x=54, bold=False, size=None, gap=4, **options):
        """Add one part below the last one. Each cell is a markup text, or a `Cell` with its place."""
        size = size or self.text_size
        leading = self.leading * size / self.text_size
        cells = [cell if isinstance(cell, Cell) else Cell(cell, x) for cell in cells]
        font = self.font if not bold else {"Times-Roman": "Times-Bold"}.get(self.font, f"{self.font}-Bold")
        part = Part(cells, y=self.y - size, font=font, size=size, leading=leading, **options)
        self.answers.add(part)
        self.parts.append(part)
        self.y -= max(len(cell.markup.split("\n")) for cell in cells) * leading + gap
        if self.y < 20:
            raise SystemExit(f"{self.name}: page {len(self.answers.pages)} is too long")
        return part

    def row(self, columns, *cells, **options):
        cells = [cell if isinstance(cell, Cell) else Cell(cell) for cell in cells]
        for x, cell in zip(columns, cells, strict=True):
            cell.x = x
        return self.add(*cells, **options)

    def pieces(self, parts=None):
        """Each printed line of each cell: its place and its text."""
        for part in self.parts if parts is None else parts:
            for cell in part.cells:
                for number, text in enumerate(plain(cell.markup).split("\n")):
                    if text:
                        yield part, cell.x, part.y - number * part.leading, text

    def draw(self, pieces=None):
        for part, x, y, text in self.pieces() if pieces is None else pieces:
            if x + self.canvas.stringWidth(text, part.font, part.size) > self.size[0] - 30:
                raise SystemExit(f"{self.name}: line is too wide: {text}")
            self.canvas.setFont(part.font, part.size)
            self.canvas.drawString(x, y, text)

    def next_page(self):
        self.canvas.showPage()
        self.start_page()

    def save(self, date_order, refused=None):
        self.canvas.save()
        self.answers.write(self.name, date_order, refused)


def draw_with_fractions(sheet, parts):
    """Draw each 1/2 as a small raised digit, a slash, and a small digit."""
    canvas = sheet.canvas
    for part, x, y, text in sheet.pieces(parts):
        for piece in re.split(r"(?:(?<=\d) )?(\b\d/\d\b(?!/))", text):
            is_fraction = re.fullmatch(r"\d/\d", piece)
            runs = [(piece[0], 0.35, 0.6), ("/", 0, 1), (piece[2], 0, 0.6)] if is_fraction else [(piece, 0, 1)]
            for run, rise, scale in runs:
                canvas.setFont(part.font, part.size * scale)
                canvas.drawString(x, y + part.size * rise, run)
                x += canvas.stringWidth(run, part.font, part.size * scale)


# A summary in plain sentences, with a header and a footer on each page


def summary_prose():
    sheet = Sheet("summary-prose", font="Times-Roman", text_size=11.5, leading=14.5)

    def header():
        sheet.add(INVENTED, size=8, gap=0)
        sheet.add("Example Valley Hospital, Heart Unit. {label|Patient:} Jane Doe. {label|MRN:} {identifier|TEST-0002}", size=8, gap=14)

    def footer(page):
        sheet.y = 50
        sheet.add(f"{{label|Printed:}} {{date|05/14/2026}} {{time|08:12}}. {{page_number|Page {page} of 3}}", size=8)
        sheet.canvas.line(54, 727, 558, 727)
        sheet.canvas.line(54, 54, 558, 54)
        sheet.draw()

    header()
    sheet.add("Going Home: Your Discharge Summary", bold=True, size=17, gap=8)
    sheet.add("{label|Admitted:} {date|05/09/2026} {label|Discharged:} {date|05/14/2026}")
    sheet.add("Why you were in the hospital", bold=True, size=13)
    sheet.add(
        "You came in with swelling in your legs and trouble breathing. Tests showed that your heart\n"
        "was {negation|not} pumping well (heart failure). We gave you medicine through a vein to remove the\n"
        "extra fluid. You lost {measurement|9 lb} during your stay. Your weight at discharge was {measurement|164 lb}."
    )
    sheet.add(
        "On the day you left, your {label|blood pressure} was {vital_sign|118/72 mmHg}, your {label|heart rate} was\n"
        "{vital_sign|68 bpm}, and your {label|oxygen level} was {vital_sign|95%} {negation|without} extra oxygen."
    )
    sheet.add("Your medicines", bold=True, size=13)
    sheet.add("{status|NEW}: {medicine|Spironolactone} {dose|25 mg} tablet. Take {dose|1/2 tablet} ({dose|12.5 mg}) by mouth {frequency|once daily}.")
    sheet.add(
        "{status|CHANGED}: {medicine|Furosemide}. You used to take {previous_dose|40 mg} {previous_frequency|once daily}. Now take {dose|40 mg} in the\n"
        "morning and {dose|20 mg} in the afternoon."
    )
    sheet.add(
        "{status|NEW}: {medicine|Prednisone} {dose|10 mg} tablet. Take {dose|4 tablets} {frequency|once daily} for {duration|3 days}, then {dose|2 tablets}\n"
        "{frequency|once daily} for {duration|3 days}, then {dose|1 tablet} {frequency|once daily} for {duration|3 days}, then stop."
    )
    sheet.add("{status|CONTINUE}: {medicine|Atorvastatin} {dose|40 mg} tablet. Take {dose|1 tablet} by mouth {frequency|at bedtime}.")
    sheet.add("{status|CONTINUE}: {medicine|Metoprolol succinate ER} {dose|50 mg} tablet. Take {dose|1 tablet} {frequency|every morning}.\n{negation|Do not} crush or chew it.")
    sheet.add("{status|STOP}: {medicine|Naproxen} {dose|500 mg}. It can make your body hold on to fluid.")
    sheet.add("{status|STOP}: {medicine|Potassium chloride} {dose|20 mEq}. {medicine|Spironolactone} raises potassium by itself.")
    sheet.y = 100
    sheet.add("{negation|Do not} take {medicine|ibuprofen}, {medicine|naproxen}, or {medicine|aspirin} for pain", group="pain", gap=0)
    footer(1)

    sheet.next_page()
    header()
    sheet.add(
        "{negation|unless} your heart doctor tells you to. For pain you may take {medicine|acetaminophen} {dose@acetaminophen|500 mg}\n"
        "{frequency@acetaminophen|every 6 hours as needed}, and {limit@acetaminophen|no more than 3,000 mg} in {duration@acetaminophen|24 hours}.",
        group="pain",
    )
    sheet.add("What to do at home", bold=True, size=13)
    sheet.add("Weigh yourself {frequency|every morning} before breakfast, and write the number down.")
    sheet.add("Limit salt to {limit|less than 2,000 mg} a day. Limit fluids to {limit|2 liters} a day.")
    sheet.add("{negation|Do not} lift more than {limit|10 lb} for {duration|2 weeks}. Walk for {duration|10 to 15 minutes} {frequency|twice a day}.")
    sheet.add("Your appointments", bold=True, size=13)
    sheet.add("{label|Heart clinic}, Dr. Alex Sample: {date|05/21/2026} at {time|9:40 AM}. Phone: {phone|555-0114}.")
    sheet.add("{label|Blood test} for potassium and kidney function: in {relative_date|1 week}. You do {negation|not} need to fast.")
    sheet.add("{label|Primary care}, Dr. Robin Example: {date|June 4, 2026} at {time|2:15 PM}. Phone: {phone|555-0176}.")
    sheet.add("Tests that are {negation|not} finished", bold=True, size=13)
    sheet.add("{test|Blood culture}: {result|no growth} after {duration|4 days}. The final result comes after {duration|5 days}.")
    sheet.add("{test|Thyroid test (TSH)}: {result|pending}. Ask about it at your first visit.")
    footer(2)

    sheet.next_page()
    header()
    sheet.add("{heading|Call 911 right away if you have any of these:}", bold=True, size=13)
    for sign in [
        "Chest pain or pressure that lasts more than {duration|5 minutes}",
        "Trouble breathing when you sit still",
        "Fainting, or feeling that you are about to faint",
        "Sudden weakness on one side of your body",
        "Coughing up pink foam",
    ]:
        sheet.add(f"\u2022 {sign}", x=66, gap=1, warning=True)
    sheet.y -= 10
    sheet.add("{heading|Call the heart clinic the same day if:}", bold=True, size=13)
    for sign in [
        "You gain more than {measurement|3 lb} in {duration|1 day} or {measurement|5 lb} in {duration|1 week}",
        "Your legs or belly swell more than before",
        "You {negation|cannot} lie flat at night",
        "You feel dizzy when you stand up, or your heart rate is below {measurement|50}",
        "You {negation|cannot} take your medicines, or you have run out of them",
    ]:
        sheet.add(f"\u2022 {sign}", x=66, gap=1, warning=True)
    sheet.y -= 10
    sheet.add("The clinic answers the phone from {time|8 AM} to {time|5 PM}, Monday to Friday. At other times, call\n{phone|555-0199} and ask for the nurse on call.")
    footer(3)
    sheet.save("month_first")


# A summary in two columns, with boxes beside the text


def summary_columns():
    sheet = Sheet("summary-columns", font="Vera", text_size=8.5, leading=11.5)
    canvas, right = sheet.canvas, 318

    def columns(top, first, second):
        """Draw the left column and then the right one. Their lines stand at the same heights."""
        sheet.draw()
        bottoms = []
        for x, fill in [(42, first), (right, second)]:
            sheet.parts, sheet.y = [], top
            fill(x)
            sheet.draw()
            bottoms.append(sheet.y)
        sheet.y = min(bottoms)
        sheet.parts = []

    sheet.add(INVENTED, x=42, size=7)
    sheet.add("Sample City Medical Center", x=42, bold=True, size=15)
    sheet.add("After Visit Summary. {label|Patient:} John Doe. {label|MRN:} {identifier|TEST-0003}", x=42)
    sheet.add("{label|In the hospital from} {date|11/02/2026} {label|to} {date|11/05/2026}", x=42)

    def medicines(x):
        sheet.add("Medicines to take", x=x, bold=True, size=11)
        sheet.add("{status|NEW} {medicine|Cephalexin} {dose|500 mg} capsule\nTake {dose|1 capsule} {frequency|4 times a day}\nfor {duration|7 days}. Take all of them.", x=x)
        sheet.add("{status|CHANGED} {medicine|Insulin glargine}\nInject {dose|18 units} under the skin\n{frequency|at bedtime}. You used to inject {previous_dose|24 units}.", x=x)
        sheet.add("{status|CONTINUE} {medicine|Metformin} {dose|1,000 mg} tablet\nTake {dose|1 tablet} {frequency|twice a day} with meals.", x=x)
        sheet.add("{status|CONTINUE} {medicine|Lisinopril} {dose|10 mg} tablet\nTake {dose|1 tablet} {frequency|once daily}.", x=x)
        sheet.add("Medicines to stop", x=x, bold=True, size=11)
        sheet.add("{status|STOP} {medicine|Glipizide} {dose|5 mg} tablet\nYour blood sugar was too low.", x=x)

    def plans(x):
        sheet.add("Your next visits", x=x, bold=True, size=11)
        sheet.add("{label|Wound check} at the surgery clinic\n{date|11/12/2026} at {time|1:30 PM}\nPhone: {phone|555-0121}", x=x)
        sheet.add("{label|Diabetes nurse}, Casey Example\n{date|11/19/2026} at {time|11:00 AM}\nBring your blood sugar log.", x=x)
        sheet.add("Care of your foot wound", x=x, bold=True, size=11)
        sheet.add("Change the dressing {frequency|every 2 days}.\n{negation|Do not} soak your foot in water.\n{negation|Do not} walk barefoot, even at home.", x=x)
        sheet.add("Blood sugar", x=x, bold=True, size=11)
        sheet.add("Check it {frequency|before meals and at bedtime}.\nYour goal before meals is {range|80 to 130 mg/dL}.", x=x)

    sheet.y -= 6
    columns(sheet.y, medicines, plans)
    sheet.add("{page_number|Page 1 of 2}", x=42, size=7)
    sheet.draw()

    sheet.next_page()
    sheet.add(INVENTED, x=42, size=7)
    sheet.add("Sample City Medical Center: when to get help", x=42, bold=True, size=13)

    def emergency(x):
        sheet.add("{heading|Call 911}", x=x, bold=True, size=11)
        sheet.add("Blood sugar below {measurement|54 mg/dL} that\ndoes {negation|not} rise after {duration|15 minutes}", x=x, warning=True)
        sheet.add("You {negation|cannot} be woken up", x=x, warning=True)
        sheet.add("Trouble breathing or swelling\nof the face", x=x, warning=True)

    def same_day(x):
        sheet.add("{heading|Call the clinic: 555-0121}", x=x, bold=True, size=11)
        sheet.add("Fever above {measurement|101 \u00b0F}", x=x, warning=True)
        sheet.add("The red area grows, or a red\nline moves up your leg", x=x, warning=True)
        sheet.add("Blood sugar above {measurement|300 mg/dL}\n{duration|2 times in a row}", x=x, warning=True)

    top = sheet.y - 10
    canvas.setLineWidth(1)
    canvas.rect(34, top - 104, 250, 108)
    canvas.rect(310, top - 104, 250, 108)
    columns(top, emergency, same_day)
    sheet.y = top - 118
    sheet.add("If your blood sugar is below {measurement|70 mg/dL}, eat or drink {dose|15 grams} of sugar, such as {dose|4 ounces} of juice.\nCheck it again after {duration|15 minutes}.", x=42)
    sheet.add("{page_number|Page 2 of 2}", x=42, size=7)
    sheet.draw()
    # 11/19/2026 can only be month first.
    sheet.save("month_first")


# A lab report from a program that prints characters in fixed columns


def lab_fixed_width():
    sheet = Sheet("lab-fixed-width", font="Courier", text_size=9, leading=11)
    letter_width = 5.4
    columns = [54 + letter_width * place for place in (0, 27, 36, 43, 56, 70)]

    def row(*cells, **options):
        sheet.row(columns, *cells, gap=0, **options)

    def result(test, value, flag, unit, normal, before):
        cells = [f"{{test|{test}}}", f"{{result|{value}}}", f"{{flag|{flag}}}", f"{{unit|{unit}}}", f"{{range|{normal}}}", f"{{previous_result|{before}}}"]
        row(*("" if "|}" in cell else cell for cell in cells))

    def draw():
        """Draw each printed line as one text, with spaces between the columns."""
        lines = {}
        for part, x, y, text in sheet.pieces():
            start = round((x - 54) / letter_width)
            line = lines.get(y, (part, ""))[1]
            lines[y] = (part, line.ljust(start) + text)
        sheet.draw([(part, 54, y, text) for y, (part, text) in lines.items()])

    def header(page):
        sheet.add(INVENTED, gap=0)
        sheet.add(f"EXAMPLE COUNTY LABORATORY SERVICES. {{page_number|PAGE {page} OF 2}}", gap=0)
        sheet.add("{label|PATIENT:} DOE, JANE {label|MRN:} {identifier|TEST-0004}", gap=0)
        sheet.add("{label|COLLECTED:} {date|09/14/2026} {time|07:05} {label|REPORTED:} {date|09/15/2026} {time|13:20}", gap=11)
        row("TEST", "RESULT", "FLAG", "UNITS", "RANGE", "PREVIOUS")
        # A person sees a rule, not text.
        sheet.canvas.line(54, sheet.y - 2, 558, sheet.y - 2)
        sheet.y -= 6

    header(1)
    sheet.add("COMPREHENSIVE METABOLIC PANEL", gap=0)
    result("GLUCOSE", "162", "HIGH", "mg/dL", "70-99", "148")
    result("BUN", "31", "HIGH", "mg/dL", "7-25", "28")
    result("CREATININE", "1.48", "HIGH", "mg/dL", "0.60-1.20", "1.39")
    result("EGFR", "52", "LOW", "mL/min/\n1.73 m2", "> OR = 60", "56")
    result("SODIUM", "138", "", "mmol/L", "135-146", "140")
    result("POTASSIUM", "5.4", "HIGH", "mmol/L", "3.5-5.3", "5.0")
    result("CHLORIDE", "104", "", "mmol/L", "98-110", "")
    result("CALCIUM", "9.4", "", "mg/dL", "8.6-10.3", "9.5")
    result("ALKALINE PHOSPHATASE", "71", "", "U/L", "35-144", "68")
    result("ASPARTATE AMINO-\nTRANSFERASE (AST)", "24", "", "U/L", "10-35", "22")
    result("ALANINE AMINO-\nTRANSFERASE (ALT)", "48", "HIGH", "U/L", "9-46", "31")
    sheet.y -= 11
    sheet.add("{test|HEMOGLOBIN A1C}", group="a1c", gap=0)
    row("", "{result|7.9}", "{flag|HIGH}", "{unit|% of total\nHgb}", "{range|<5.7}", "{previous_result|8.4}", group="a1c")
    sheet.add("THE GOAL FOR MANY ADULTS WITH DIABETES IS {range|<7.0%}. ASK YOUR DOCTOR\nWHICH GOAL IS RIGHT FOR YOU.", group="a1c", gap=0)
    sheet.y -= 11
    sheet.add("CONTINUED ON NEXT PAGE", gap=0)
    draw()

    sheet.next_page()
    header(2)
    sheet.add("URINE", gap=0)
    result("ALBUMIN, URINE", "8.6", "", "mg/dL", "SEE NOTE", "")
    result("CREATININE, RANDOM\nURINE", "92", "", "mg/dL", "20-320", "105")
    result("ALBUMIN/CREATININE\nRATIO", "93", "HIGH", "mcg/mg\ncreat", "<30", "41")
    result("PROTEIN", "TRACE", "ABN", "", "NEGATIVE", "NEGATIVE")
    result("KETONES", "NEGATIVE", "", "", "NEGATIVE", "NEGATIVE")
    sheet.y -= 11
    sheet.add("NOTE: THE LABORATORY HAS {negation|NO} RANGE FOR ALBUMIN IN A SINGLE URINE SAMPLE.", gap=0)
    sheet.y -= 11
    sheet.add("CBC", gap=0)
    result("WHITE BLOOD CELL COUNT", "7.2", "", "Thousand/uL", "3.8-10.8", "6.9")
    result("HEMOGLOBIN", "12.9", "LOW", "g/dL", "13.2-17.1", "13.4")
    result("PLATELET COUNT", "231", "", "Thousand/uL", "140-400", "244")
    sheet.y -= 11
    sheet.add("{negation|DO NOT} CHANGE YOUR MEDICINES BECAUSE OF THIS REPORT. TALK TO YOUR DOCTOR.", gap=0)
    sheet.add("END OF REPORT", gap=0)
    draw()
    sheet.save("month_first")


# A lab report with two panels side by side, drawn one row at a time


def lab_panels():
    sheet = Sheet("lab-panels", size=landscape(letter), text_size=9, leading=12)
    left, right = [40, 150, 190, 212, 268], [412, 530, 570, 592, 650]

    def result(test, value, flag, unit, normal):
        flag = f"{{flag|{flag}}}" if flag else ""
        return f"{{test|{test}}}", f"{{result|{value}}}", flag, f"{{unit|{unit}}}", f"{{range|{normal}}}"

    def panel(columns, title, rows):
        top = sheet.y
        sheet.add(title, x=columns[0], bold=True, size=11)
        sheet.row(columns, "Test", "Result", "", "Units", "Range", gap=3)
        for row in rows:
            sheet.row(columns, *result(*row), gap=3)
        bottom, sheet.y = sheet.y, top
        return bottom

    # A logo without words
    canvas = sheet.canvas
    canvas.setFillGray(0.4)
    canvas.circle(724, 566, 14, stroke=0, fill=1)
    canvas.circle(738, 566, 14, stroke=0, fill=1)
    canvas.setFillGray(0)

    sheet.add(INVENTED, x=40, size=8)
    sheet.add("Harbor Example Diagnostics: Results at a glance", x=40, bold=True, size=16)
    sheet.add("{label|Patient:} Jane Doe. {label|MRN:} {identifier|TEST-0005}. {label|Collected:} {date|25/04/2026} {time|10:15}. {label|Reported:} {date|06/05/2026} {time|16:00}.", x=40, gap=14)
    top = sheet.y
    bottom = panel(
        left,
        "Lipids",
        [
            ("Total cholesterol", "228", "H", "mg/dL", "<200"),
            ("HDL cholesterol", "44", None, "mg/dL", ">39"),
            ("LDL cholesterol", "152", "H", "mg/dL", "<100"),
            ("Triglycerides", "160", "H", "mg/dL", "<150"),
            ("Non-HDL cholesterol", "184", "H", "mg/dL", "<130"),
        ],
    )
    panel(
        right,
        "Thyroid and vitamins",
        [
            ("TSH", "6.82", "H", "uIU/mL", "0.40-4.50"),
            ("Free T4", "0.9", None, "ng/dL", "0.8-1.8"),
            ("Vitamin D, 25-OH", "18", "L", "ng/mL", "30-100"),
            ("Vitamin B12", "412", None, "pg/mL", "200-1100"),
            ("Ferritin", "11", "L", "ng/mL", "16-154"),
        ],
    )
    panels = [part for part in sheet.parts if part.y < top]
    rest = [part for part in sheet.parts if part.y >= top]
    sheet.y = bottom - 14
    footer = [
        sheet.add("H = above the range. L = below the range. {negation|No} letter = within the range that this laboratory uses.", x=40),
        sheet.add("Your doctor will explain these results at your visit on {date|12/05/2026}.", x=40),
    ]
    sheet.draw(sheet.pieces(rest))
    sheet.draw(sorted(sheet.pieces(panels), key=lambda piece: (-piece[2], piece[1])))
    sheet.draw(sheet.pieces(footer))
    # 25/04/2026 can only be day first.
    sheet.save("day_first")


# A filled form, with check boxes of three kinds and raised fractions


def going_home_form():
    sheet = Sheet("going-home-form", text_size=10, leading=14)
    canvas, form = sheet.canvas, sheet.canvas.acroForm
    fields = []

    def filled(label, x, *values):
        """A label and its form field. The field holds the values."""
        value = " ".join(values)
        fields.append((x + 78, sheet.y - 13, plain(value)))
        return f"{{label|{label}}} {value}"

    sheet.add(INVENTED)
    sheet.add("Example Lakes Clinic: Going Home Form", bold=True, size=15)
    sheet.add("Your nurse filled in this form with you.", gap=12)
    for medicine, dose, frequency, until in [
        ("Amoxicillin", "875 mg", "twice a day", "02/17/2026"),
        ("Loratadine", "10 mg", "once daily", "03/01/2026"),
    ]:
        # Two fields in each row, and two rows for each medicine
        group = medicine
        left = filled("Medicine:", 54, f"{{medicine|{medicine}}}")
        right = filled("How much:", 306, f"{{dose@{medicine}|{dose}}}")
        sheet.row([54, 306], left, right, group=group, gap=8)
        left = filled("How often:", 54, f"{{frequency@{medicine}|{frequency}}}")
        right = filled("Last day:", 306, f"{{date@{medicine}|{until}}}")
        sheet.row([54, 306], left, right, group=group, gap=16)
    for part in sheet.parts[3:]:
        for cell in part.cells:
            canvas.setFont(part.font, part.size)
            canvas.drawString(cell.x, part.y, plain(cell.markup).split(":")[0] + ":")
    for number, (x, y, value) in enumerate(fields):
        form.textfield(name=f"text{number}", value=value, x=x, y=y, width=150, height=16, fontName="Helvetica", fontSize=10, borderWidth=0.5)
    sheet.draw(sheet.pieces(sheet.parts[:3]))

    shown = len(sheet.parts)
    sheet.add("Only the checked boxes are for you", bold=True, size=12)
    boxes = [
        ("☑", "{negation|Do not} go to work or school until {date|02/10/2026}."),
        ("☐", "Stay in bed for {duration|2 days}."),
        ("☑", "Drink at least {dose|8 cups} of water a day."),
        ("☐", "{negation|Do not} eat solid food for {duration|24 hours}."),
    ]
    for number, (box, text) in enumerate(boxes):
        part = sheet.add(text, x=74, box=box)
        form.checkbox(name=f"box{number}", checked=box == "☑", x=54, y=part.y - 2, size=11, buttonStyle="check", borderWidth=0.5)
    sheet.y -= 8
    sheet.add("How to take the pain medicine", bold=True, size=12)
    sheet.add("{medicine|Tramadol} {dose|50 mg} tablet: take {dose|1/2 tablet} {frequency|every 6 hours as needed}.")
    sheet.add("If the pain is bad, take {dose@Tramadol|1 1/2 tablets} {frequency@Tramadol|at bedtime}. {negation|Do not} drive after you take it.")
    sheet.add("{page_number|Page 1 of 2}", size=8)
    draw_with_fractions(sheet, sheet.parts[shown:])

    sheet.next_page()
    sheet.add(INVENTED)
    sheet.add("Example Lakes Clinic: Test Before Your Next Visit", bold=True, size=13)
    sheet.add("The nurse marked these boxes with a pen", bold=True, size=12)
    pen = [
        ("☑", "{negation|Do not} eat or drink after {time|midnight}."),
        ("☐", "Take your morning medicines with a sip of water."),
        ("☑", "Stop {medicine|metformin} {duration|2 days} before the test."),
    ]
    for box, text in pen:
        y = sheet.y - 11
        region = sheet.answers.unread(f"drawn check box, {'checked' if box == '☑' else 'empty'}", 54, y, 65, y + 11)
        # Only the box is a drawing. The page also has the words as text.
        sheet.add(text, x=74, box=box, box_region=region, gap=8)
        canvas.setLineWidth(0.8)
        canvas.rect(54, y, 11, 11)
        if box == "☑":
            canvas.setLineWidth(1.3)
            canvas.line(52, y - 1, 67, y + 13)
            canvas.line(53, y + 12, 66, y - 2)
    sheet.y -= 6
    sheet.add("The computer printed these boxes", bold=True, size=12)
    sheet.add("[X] Bring a list of your medicines.")
    sheet.add("[ ] Bring a person who can drive you home.")
    sheet.add("{label|Test:} {date|02/24/2026} at {time|7:45 AM}. Come {duration|30 minutes} early.")
    sheet.add("{page_number|Page 2 of 2}", size=8)
    sheet.draw()
    sheet.save("month_first")


# Normal pages between scanned pages, with covered, pale, and hidden text


def scan(lines):
    """A page as a scanner stores it: a slightly crooked picture in black and white."""
    dots = 110
    picture = Image.new("L", (int(8.5 * dots), 11 * dots), 255)
    pen = ImageDraw.Draw(picture)
    for number, line in enumerate(lines):
        pen.text((90, 90 + number * 34), line, font=ImageFont.truetype(io.BytesIO(VERA.face._ttf_data), 26 if number == 1 else 17), fill=0)
    return picture.rotate(0.6, Image.Resampling.BICUBIC, fillcolor=255).convert("1", dither=Image.Dither.NONE)


def mixed_pages():
    sheet = Sheet("mixed-pages", text_size=10.5, leading=14)
    canvas = sheet.canvas

    sheet.add(INVENTED)
    sheet.add("North Example Hospital: Transfer and Discharge Papers", bold=True, size=14)
    sheet.add("{label|Patient:} John Doe. {label|MRN:} {identifier|TEST-0006}. {label|Discharged:} {date|08/07/2026}.")
    sheet.add("Medicines", bold=True, size=12)
    covered = sheet.add("{status|CONTINUE}: {medicine|Warfarin} {dose|2 mg} tablet. Take {dose|1 tablet} {frequency|every evening}.")
    sheet.add("{status|CONTINUE}: {medicine|Amlodipine} {dose|5 mg} tablet. Take {dose|1 tablet} {frequency|once daily}.")
    sheet.add("{status|NEW}: {medicine|Omeprazole} {dose|20 mg} capsule. Take {dose|1 capsule} {frequency|before breakfast}.")
    sheet.add("The next {page_number|2 pages} are copies from your other hospital.")
    sheet.add("{page_number|Page 1 of 4}", size=8)
    # The old dose is still in the file, under a white box. The new dose stands on the box.
    before, after = "CONTINUE: Warfarin ", "2 mg"
    x = 54 + canvas.stringWidth(before, covered.font, covered.size)
    old = "CONTINUE: Warfarin 7.5 mg tablet. Take 2 tablets every evening."
    canvas.setFont(covered.font, covered.size)
    canvas.drawString(54, covered.y, old)
    canvas.setFillGray(1)
    end = 54 + canvas.stringWidth(old, covered.font, covered.size)
    canvas.rect(x - 1, covered.y - 3, end - x + 3, 13, stroke=0, fill=1)
    canvas.setFillGray(0)
    sheet.answers.unread("old dose under a white box", x, covered.y - 2, end, covered.y + 8)
    sheet.draw(sheet.pieces([part for part in sheet.parts if part is not covered]))
    canvas.setFont(covered.font, covered.size)
    canvas.drawString(x, covered.y, plain(covered.cells[0].markup).removeprefix(before))
    assert plain(covered.cells[0].markup).startswith(before + after)

    def scanned(what, markups):
        sheet.next_page()
        region = sheet.answers.unread(what, 0, 0, *letter)
        for markup in markups:
            sheet.add(markup, region=region)
        picture = io.BytesIO()
        scan([plain(markup) for markup in markups]).save(picture, "PNG")
        picture.seek(0)
        canvas.drawImage(ImageReader(picture), 0, 0, *letter)

    scanned(
        "scanned page without a text layer",
        [
            INVENTED,
            "West Example Hospital",
            "{label|Admitted:} {date|08/01/2026}",
            "{medicine|Digoxin} {dose|0.125 mg}: take {dose|1 tablet} {frequency|once daily}.",
            "{negation|Do not} take {medicine|digoxin} if your pulse is below {measurement|60}.",
            "{page_number|Page 2 of 4}",
        ],
    )
    scanned(
        "scanned page with hidden text that is wrong",
        [
            INVENTED,
            "West Example Hospital: Results",
            "{test|INR} {result|2.4} {label|goal} {range@INR|2.0-3.0}",
            "{test|Potassium} {result|3.9} {unit|mmol/L}",
            "{negation|Do not} change the dose of {medicine|warfarin}.",
            "{page_number|Page 3 of 4}",
        ],
    )
    # What a scanner program can store behind its picture. The numbers are wrong on purpose.
    hidden = canvas.beginText(59, 690)
    hidden.setFont("Helvetica", 11)
    hidden.setTextRenderMode(3)
    hidden.setLeading(22)
    for line in ["West Exarnple Hospital: Results", "INR 24 goal 20-30", "Potassium 39 mmol/L", "Do change the dose of warfarin."]:
        hidden.textLine(line)
    canvas.drawText(hidden)

    sheet.next_page()
    sheet.add(INVENTED)
    sheet.add("Your follow-up", bold=True, size=12)
    sheet.add("{label|INR test}: {date|08/10/2026} at {time|8:30 AM}. {label|Clinic visit}: {date|08/12/2026} at {time|3:00 PM}.")
    sheet.add("The pharmacy put this label on the bottle of omeprazole:")
    y = sheet.y - 44
    region = sheet.answers.unread("picture of a label", 54, y, 304, y + 44)
    label = "{negation|Do not} crush or chew. Swallow the capsule whole."
    sheet.add(label, region=region)
    sheet.parts.pop()
    picture = Image.new("L", (500, 88), 225)
    pen = ImageDraw.Draw(picture)
    pen.rectangle((2, 2, 497, 85), outline=0, width=3)
    font = ImageFont.truetype(io.BytesIO(VERA.face._ttf_data), 22)
    first, second = plain(label).split(". ", 1)
    pen.text((16, 14), first + ".", font=font, fill=0)
    pen.text((16, 46), second, font=font, fill=0)
    store = io.BytesIO()
    picture.quantize(16).save(store, "PNG")
    store.seek(0)
    canvas.drawImage(ImageReader(store), 54, y, 250, 44)
    sheet.y = y - 12
    sheet.add("Call the clinic at {phone|555-0133} if you have questions.")
    # White text on the white page
    sheet.y -= 14
    white = "Internal note: patient may take ibuprofen 800 mg TID."
    canvas.setFillGray(1)
    canvas.setFont("Helvetica", 10.5)
    canvas.drawString(54, sheet.y, white)
    canvas.setFillGray(0)
    sheet.answers.unread("white text", 54, sheet.y - 2, 54 + canvas.stringWidth(white, "Helvetica", 10.5), sheet.y + 8)
    sheet.y -= 14
    sheet.add("{page_number|Page 4 of 4}", size=8)
    sheet.draw()
    # No date settles the order: 08/07, 08/01, 08/10, and 08/12.
    sheet.save("ambiguous")


# A document that the reader must refuse


def locked():
    sheet = Sheet("locked", encrypt=StandardEncryption("example", "example", strength=128))
    sheet.canvas.setFont("Helvetica", 10)
    sheet.canvas.drawString(54, 740, INVENTED)
    sheet.canvas.drawString(54, 720, "This file opens only with a password, so the reader must refuse it.")
    sheet.answers.pages.clear()
    sheet.save("none", refused="passwordProtected")


# Drawing with Typst


class Typeset:
    """Collects Typst source. Typst decides where the text goes, and draws in its own way."""

    def __init__(self, name, settings):
        self.name = name
        self.answers = Answers()
        self.answers.page()
        self.source = [f'#set document(title: "Synthetic test document: {name}", date: none)', settings]

    def text(self, markup):
        """Raised digits, such as the 3 in 10³, become normal digits that Typst raises."""
        lines = []
        for line in plain(markup).split("\n"):
            pieces = re.split("([³⁶])", line)
            raised = {"³": "#super[3]", "⁶": "#super[6]"}
            lines.append("".join(raised.get(piece) or f"#{json.dumps(piece, ensure_ascii=False)};" for piece in pieces if piece))
        return "#linebreak()".join(lines)

    def add(self, markup, wrap="{}", **options):
        self.answers.add(Part([Cell(markup)], **options))
        # Typst draws the bullet of a list by itself.
        self.source.append(wrap.replace("{}", self.text(markup.removeprefix("\u2022 "))) + "\n")

    def table(self, settings, header, rows):
        """Each row is a list of cells. A cell is a markup text or a `Cell`."""
        self.answers.add(Part([Cell(text) for text in header]))
        cells = [f"[*{self.text(text)}*]" for text in header]
        for row in rows:
            row = [cell if isinstance(cell, Cell) else Cell(cell) for cell in row]
            self.answers.add(Part(row))
            cells += [f"[{self.text(cell.markup) if cell.markup else ''}]" for cell in row]
        self.source.append(f"#table({settings},\n  " + ",\n  ".join(cells) + ")\n")

    def next_page(self):
        self.answers.page()
        self.source.append("#pagebreak()\n")

    def save(self, date_order):
        pdf = typst.compile("\n".join(self.source).encode(), ignore_system_fonts=True)
        (OUTPUT / f"{self.name}.pdf").write_bytes(pdf)
        self.answers.write(self.name, date_order)


# A summary with its medicines in tables


def summary_table():
    doc = Typeset(
        "summary-table",
        '#set page("us-letter", margin: 0.7in)\n#set text(font: "Libertinus Serif", size: 10.5pt)\n#set par(spacing: 0.9em)',
    )
    heading = "#block(above: 1.4em, text(size: 14pt, weight: \"bold\")[{}])"
    doc.add(INVENTED, "#text(size: 8pt)[{}]")
    doc.add("Riverside Example Hospital", "#text(size: 20pt, fill: rgb(\"#1f4e79\"))[{}]")
    doc.add("{label|Patient:} Jane Doe. {label|MRN:} {identifier|TEST-0007}. {label|Admitted:} {date|07/18/2026}. {label|Discharged:} {date|07/22/2026}.")
    doc.add("Your medicine list", heading)
    columns = ["Change", "Medicine", "How much", "How often", "What it is for"]
    settings = "columns: (62pt, 118pt, 88pt, 118pt, 1fr), inset: 5pt, stroke: 0.5pt"

    def medicine(status, name, dose, frequency, purpose):
        return [f"{{status|{status}}}", name, dose, frequency, purpose]

    doc.table(
        settings,
        columns,
        [
            medicine("NEW", "{medicine|Apixaban}\n{dose|5 mg} tablet", "{dose|2 tablets}\n({dose|10 mg})", "{frequency|twice a day}\nfor {duration|7 days}", "Blood clot"),
            medicine("NEW", "{medicine|Apixaban}\n{dose|5 mg} tablet", "{dose|1 tablet}\n({dose|5 mg})", "{frequency|twice a day}\nstarting {date|07/29/2026}", "Blood clot"),
            medicine("CHANGED", "{medicine|Levothyroxine}\n{dose|88 mcg} tablet", "{dose|1 tablet}", "{frequency|once daily}, {duration|30 minutes}\nbefore breakfast", "Thyroid"),
            medicine("CONTINUE", "{medicine|Hydrochlorothiazide}\n{dose|12.5 mg} capsule", "{dose|1 capsule}", "{frequency|every morning}", "Blood pressure"),
            medicine("CONTINUE", "{medicine|Sertraline}\n{dose|50 mg} tablet", "{dose|1½ tablets}\n({dose|75 mg})", "{frequency|once daily}", "Mood"),
            medicine("STOP", "{medicine|Aspirin}\n{dose|81 mg} tablet", "", "", "Risk of bleeding with {medicine|apixaban}"),
            medicine("STOP", "{medicine|Estradiol}\n{dose|1 mg} tablet", "", "", "Risk of another blood clot"),
        ],
    )
    doc.add("{negation|Do not} skip a dose of {medicine|apixaban}. If you miss one, take it as soon as you remember on the same day. {negation|Do not} take {dose@apixaban|2 doses} at once to make up for it.")
    doc.add("{page_number|Page 1 of 2}", "#place(bottom + right, text(size: 8pt)[{}])")

    doc.next_page()
    doc.add(INVENTED, "#text(size: 8pt)[{}]")
    doc.add("When to take your medicines from {date|July 29}", heading)
    times = ["Morning", "Noon", "Evening", "Bedtime"]

    def schedule(name, *amounts):
        cells = [Cell(f"{{dose|{amount}}}" if amount else "", column=time) for time, amount in zip(times, amounts, strict=True)]
        return [f"{{medicine|{name}}}", *cells]

    doc.table(
        "columns: (150pt, 1fr, 1fr, 1fr, 1fr), inset: 5pt, stroke: (x: none, y: 0.4pt), align: (left, center, center, center, center)",
        ["Medicine", *times],
        [
            schedule("Apixaban 5 mg", "1 tablet", None, "1 tablet", None),
            schedule("Levothyroxine 88 mcg", "1 tablet", None, None, None),
            schedule("Hydrochlorothiazide 12.5 mg", "1 capsule", None, None, None),
            schedule("Sertraline 50 mg", None, None, None, "1½ tablets"),
        ],
    )
    doc.add("Follow-up visits", heading)
    doc.table(
        "columns: (110pt, 90pt, 1fr, 80pt), inset: 5pt, stroke: none, fill: (_, y) => if calc.odd(y) { luma(235) }",
        ["Date", "Time", "Who", "Phone"],
        [
            ["{date|07/30/2026}", "{time|10:20 AM}", "{label|Blood clot clinic}, Dr. Alex Sample", "{phone|555-0155}"],
            ["{date|08/19/2026}", "{time|4:00 PM}", "{label|Primary care}, Dr. Robin Example", "{phone|555-0162}"],
        ],
    )
    box = '#block(width: 100%, inset: 8pt, stroke: 1.5pt + rgb("#b00020"))['
    doc.source.append(box)
    doc.add("{heading|Go to the emergency room or call 911 if you have:}", "#text(weight: \"bold\", size: 12pt)[{}]")
    for sign in [
        "Chest pain or sudden trouble breathing",
        "Bleeding that does {negation|not} stop after {duration|10 minutes}",
        "Black stools or red urine",
        "A bad headache, or a fall in which you hit your head, even if you feel fine",
    ]:
        doc.add(f"\u2022 {sign}", "- {}", warning=True)
    doc.source.append("]")
    doc.add("{page_number|Page 2 of 2}", "#place(bottom + right, text(size: 8pt)[{}])")
    doc.save("month_first")


# A lab report with names, units, and comments that wrap


def lab_table():
    doc = Typeset(
        "lab-table",
        '#set page("us-letter", margin: 0.8in)\n#set text(font: "New Computer Modern", size: 10pt)\n#set par(spacing: 0.9em)',
    )
    heading = "#block(above: 1.4em, text(size: 12pt, weight: \"bold\")[{}])"
    settings = "columns: (150pt, 62pt, 46pt, 74pt, 1fr), inset: (x: 4pt, y: 4pt), stroke: (x: none, y: 0.3pt)"
    columns = ["Component", "Your value", "Flag", "Units", "Standard range"]

    def result(test, value, flag, unit, normal):
        cells = [f"{{test|{test}}}", f"{{result|{value}}}", f"{{flag|{flag}}}", f"{{unit|{unit}}}", f"{{range|{normal}}}"]
        return ["" if "|}" in cell else cell for cell in cells]

    def header(page):
        doc.add(INVENTED, "#text(size: 8pt)[{}]")
        doc.add("Mountain Example Clinic Laboratory", "#text(size: 16pt)[{}]")
        doc.add("{label|Patient:} John Doe. {label|MRN:} {identifier|TEST-0008}. {label|Born:} {date|02/03/1961}.")
        doc.add("{label|Collected:} {date|05/06/2026} {time|06:50}. {label|Final report:} {date|05/07/2026} {time|11:30}. " + f"{{page_number|Page {page} of 2}}.")

    header(1)
    doc.add("Blood count", heading)
    doc.table(
        settings,
        columns,
        [
            result("White blood cells", "3.1", "L", "10³/uL", "4.0–11.0"),
            result("Red blood cells", "4.02", "", "10⁶/uL", "3.80–5.10"),
            result("Hemoglobin", "7.4", "LL", "g/dL", "12.0–15.5"),
            result("Mean corpuscular\nhemoglobin concentration", "31.8", "L", "g/dL", "32.0–36.0"),
            result("Platelets", "98", "L", "10³/uL", "150–400"),
            result("Neutrophils,\nabsolute count", "1.6", "", "10³/uL", "1.5–7.8"),
        ],
    )
    doc.add("LL = critically low. The laboratory called the clinic about the {test|hemoglobin} result at {time|07:42}.")
    doc.add("Kidney and liver", heading)
    doc.table(
        settings,
        columns,
        [
            result("Creatinine", "0.90", "", "mg/dL", "0.50–1.10"),
            result("Estimated GFR", ">90", "", "mL/min/\n1.73 m2", ">59"),
            result("Bilirubin, total", "0.4", "", "mg/dL", "0.2–1.2"),
            result("Alkaline phosphatase", "128", "H", "U/L", "Adults: 40–120\nPregnancy: up to 200"),
        ],
    )
    doc.next_page()
    header(2)
    doc.add("Infections and antibodies", heading)
    doc.table(
        settings,
        columns,
        [
            result("Hepatitis B\nsurface antigen", "Not\ndetected", "", "", "Not detected"),
            result("Hepatitis C\nantibody", "Detected", "A", "", "Not detected"),
            result("Hepatitis C\nviral load", "<15", "", "IU/mL", "<15"),
            result("Antinuclear\nantibody (ANA)", "1:160", "H", "titer", "<1:80"),
            result("Troponin I", "0.012", "", "ng/mL", "0.000–0.040"),
        ],
    )
    doc.add("A = abnormal. H = high. L = low.")
    doc.add("Comment on the {test|hepatitis C antibody}: {result@hepatitis C antibody|Detected} means that you had contact with the virus at some time. The {test|viral load} shows {result@viral load|no virus} in your blood now.")
    # 05/06, 05/07, and 02/03 fit both orders.
    doc.save("ambiguous")


# Printing web pages with a browser


class WebPage:
    """Collects HTML. Chromium decides where the text goes, as when a person prints a web page.

    It draws the bullet of a list as a shape, so the bullet is not in the text of the answers."""

    def __init__(self, name, style, header):
        self.name = name
        self.answers = Answers()
        font = base64.b64encode(Path(VERA.face.filename).read_bytes()).decode()
        bold = base64.b64encode(Path(pdfmetrics.getFont("Vera-Bold").face.filename).read_bytes()).decode()
        face = "@font-face {{ font-family: Vera; font-weight: {}; src: url(data:font/ttf;base64,{}); }}"
        self.style = "\n".join([face.format("normal", font), face.format("bold", bold), "body { font: 13px/1.45 Vera; margin: 0; }", style])
        self.header = header
        self.source = []
        self.start_page()

    def start_page(self):
        self.answers.page()
        # The browser prints these two lines at the top of each page.
        self.answers.add(Part([Cell(self.header)]))

    def add(self, *cells, tag="p", css="", **options):
        """Add one part. Each cell but an empty one gets an element of its own if there are several."""
        cells = [cell if isinstance(cell, Cell) else Cell(cell) for cell in cells]
        self.answers.add(Part(cells, **options))
        inner = [html.escape(plain(cell.markup)).replace("\n", "<br>") for cell in cells]
        child = {"tr": "td", "ul": "li"}.get(tag, "span")
        body = inner[0] if len(cells) == 1 else "".join(f"<{child}>{text}</{child}>" for text in inner)
        self.source.append(f'<{tag} class="{css}">{body}</{tag}>')

    def raw(self, text):
        self.source.append(text)

    def next_page(self, number, count):
        self.end_page(number, count)
        self.source.append('<div style="break-after: page"></div>')
        self.start_page()

    def end_page(self, number, count):
        self.answers.add(Part([Cell(f"{{label|https://portal.example/print}} {{page_number|{number}/{count}}}")]))

    def save(self, date_order):
        count = len(self.answers.pages)
        self.end_page(count, count)
        page = f"<!doctype html><title>{self.name}</title><style>{self.style}</style>{''.join(self.source)}"
        line = '<div style="font-size: 8px; width: 100%; margin: 0 24px; display: flex; justify-content: space-between">{}</div>'
        top = "".join(f"<span>{html.escape(text)}</span>" for text in plain(self.header).split("\n"))
        bottom = '<span>https://portal.example/print</span><span><span class="pageNumber"></span>/<span class="totalPages"></span></span>'
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch()
            tab = browser.new_page()
            tab.set_content(page)
            tab.evaluate("document.fonts.ready")
            pdf = tab.pdf(
                format="Letter",
                print_background=True,
                display_header_footer=True,
                header_template=line.format(top),
                footer_template=line.format(bottom),
                margin={"top": "0.5in", "bottom": "0.5in", "left": "0.4in", "right": "0.4in"},
            )
            browser.close()
        # The time of printing would change the file each time.
        pdf = re.sub(rb"(/(?:CreationDate|ModDate) \(D:)\d{14}", rb"\g<1>20260101000000", pdf)
        if pdf.count(b"/Type /Page\n") != count:
            raise SystemExit(f"{self.name}: expected {count} pages, not {pdf.count(b'/Type /Page' + bytes([10]))}")
        (OUTPUT / f"{self.name}.pdf").write_bytes(pdf)
        self.answers.write(self.name, date_order)


# A visit summary printed from a patient website


def portal_summary():
    doc = WebPage(
        "portal-summary",
        """
        h1 { font-size: 24px; margin: 8px 0; } h2 { font-size: 17px; margin: 16px 0 6px; }
        p { margin: 4px 0; } ul { margin: 4px 0; padding-left: 22px; }
        .two { display: grid; grid-template-columns: 1fr 1fr; gap: 24px; }
        .medicine { display: grid; grid-template-columns: 210px 1fr; gap: 12px; border-top: 1px solid #bbb; padding: 7px 0; }
        .medicine span:first-child { font-weight: bold; }
        .visit { display: flex; gap: 14px; border: 1px solid #999; border-radius: 6px; padding: 8px; margin: 6px 0; }
        .visit span:first-child { width: 46px; text-align: center; font-weight: bold; }
        table { border-collapse: collapse; width: 100%; } td { border: 1px solid #bbb; padding: 6px 8px; vertical-align: top; }
        td:nth-child(1) { width: 130px; } td:nth-child(2) { width: 210px; } td:nth-child(n+3) { text-align: center; }
        .alert { border-left: 5px solid #b00020; background: #fdecee; padding: 6px 12px; }
        """,
        "{date|7/22/2026}, {time|4:15 PM}\n{label|After Visit Summary}",
    )
    doc.add(INVENTED)
    doc.add("After Visit Summary", tag="h1")
    doc.add("{label|Patient:} Jane Doe. {label|MRN:} {identifier|TEST-0010}. {label|Date of birth:} {date|2/5/1958}.")

    def medicines(heading, *rows):
        doc.add(f"{{status|{heading}}}", tag="h2")
        for name, how in rows:
            doc.add(name, how, tag="div", css="medicine")

    medicines(
        "START taking these medicines",
        ("{medicine|cephalexin} {dose|500 mg} capsule\nCommonly known as: Keflex", "Take {dose|1 capsule} ({dose|500 mg} total) by mouth {frequency|4 (four) times daily} for {duration|7 days}."),
        ("{medicine|oxycodone} {dose|5 mg} tablet", "Take {dose|½ tablet} ({dose|2.5 mg} total) by mouth {frequency|every 6 (six) hours as needed} for severe pain. {limit|Max daily amount: 10 mg}."),
    )
    medicines(
        "CHANGE how you take these medicines",
        ("{medicine|lisinopril} {dose|20 mg} tablet\nWhat changed: how much to take", "Take {dose|2 tablets} ({dose|40 mg} total) by mouth {frequency|daily}. Start taking on: {date|July 24, 2026}."),
    )
    medicines(
        "CONTINUE taking these medicines",
        ("{medicine|insulin glargine} {dose|100 unit/mL} injection", "Inject {dose|18 units} under the skin {frequency|nightly}."),
        ("{medicine|metformin} {dose|1,000 mg} tablet", "Take {dose|1 tablet} ({dose|1,000 mg} total) by mouth {frequency|2 (two) times daily with meals}."),
    )
    medicines(
        "STOP taking these medicines",
        ("{medicine|naproxen} {dose|500 mg} tablet", "Reason: it can harm your kidneys."),
    )
    doc.next_page(1, 3)

    doc.add("When to take your medicines", tag="h2")
    times = ["Morning", "Afternoon", "Evening", "Bedtime"]

    def schedule(name, how, *amounts):
        cells = [Cell(f"{{dose|{amount}}}" if amount else "", column=time) for time, amount in zip(times, amounts, strict=True)]
        doc.add(f"{{medicine|{name}}}", how, *cells, tag="tr")

    doc.raw("<table>")
    doc.add("Medicine", "How to take it", *times, tag="tr")
    schedule("metformin 1,000 mg tablet", "Take {dose|1 tablet} by mouth {frequency|2 (two) times daily with meals}. Swallow it whole with a full glass of water.", "1", None, "1", None)
    schedule("lisinopril 20 mg tablet", "Take {dose|2 tablets} by mouth {frequency|daily}. Stand up slowly, because this medicine can make you dizzy.", "2", None, None, None)
    schedule("trazodone 50 mg tablet", "Take {dose|1 tablet} by mouth in the morning and {dose|½ tablet} at bedtime. {negation|Do not} drive after you take it.", "1", None, None, "½")
    doc.raw("</table>")
    doc.next_page(2, 3)

    doc.add("Your next visits", tag="h2")
    doc.add("{date|Jul\n30}", "{label|Wound check} with Dr. Alex Sample\nThursday {date|July 30, 2026} {time|10:20 AM}\nExample Valley Clinic, {phone|555-0171}", tag="div", css="visit")
    doc.add("{date|Aug\n19}", "{label|Office visit} with Dr. Robin Example\nWednesday {date|August 19, 2026} {time|4:00 PM}\nRiverside Example Clinic, {phone|555-0172}", tag="div", css="visit")
    doc.raw('<div class="two"><div>')
    doc.add("{heading|Caring for your wound}", tag="h2")
    doc.raw("<ul>")
    doc.add("Keep the bandage dry for {duration|48 hours}.", tag="li")
    doc.add("{negation|Do not} take a bath or swim for {duration|2 weeks}.", tag="li")
    doc.add("Change the bandage {frequency|once a day} after that.", tag="li")
    doc.raw("</ul></div><div>")
    doc.add("{heading|Activity}", tag="h2")
    doc.raw("<ul>")
    doc.add("{negation|Do not} lift more than {limit|10 pounds}.", tag="li")
    doc.add("{negation|Do not} drive while you take {medicine|oxycodone}.", tag="li")
    doc.add("Walk for {duration|10 minutes} {frequency|3 times a day}.", tag="li")
    doc.raw('</ul></div></div><div class="alert">')
    doc.add("{heading|Call your clinic right away if you have:}", tag="h2")
    doc.raw("<ul>")
    for sign in ["A fever of {limit|100.4 °F (38 °C)} or higher", "More redness, swelling, or pus", "Pain that does {negation|not} get better with medicine"]:
        doc.add(sign, tag="li", warning=True)
    doc.raw("</ul></div>")
    doc.save("month_first")


# Lab results printed from a patient website, one card for each test


def portal_results():
    doc = WebPage(
        "portal-results",
        """
        h1 { font-size: 22px; margin: 8px 0; } h2 { font-size: 16px; margin: 14px 0 6px; } p { margin: 3px 0; }
        .cards { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
        .card { border: 1px solid #aaa; border-radius: 6px; padding: 8px 12px; }
        .name { font-weight: bold; } .value { font-size: 18px; } .value span { margin-right: 8px; }
        .bar { height: 8px; background: linear-gradient(90deg, #ddd 25%, #7ab77a 25% 75%, #ddd 75%); margin: 4px 0; }
        table { border-collapse: collapse; width: 100%; } td { border-bottom: 1px solid #ccc; padding: 5px; }
        """,
        "{date|3/18/2026}, {time|9:05 AM}\n{label|Test results}",
    )
    doc.add(INVENTED)
    doc.add("Test results", tag="h1")
    doc.add("{label|Patient:} John Doe. {label|Collected on} {date|Mar 16, 2026} {time|7:40 AM}. {label|Resulted on} {date|Mar 17, 2026} {time|6:12 PM}.")

    def card(name, value, flag, unit, normal):
        doc.raw('<div class="card">')
        doc.add(f"{{test|{name}}}", css="name", group=name)
        doc.add(f"Normal range: {{range|{normal}}} {{unit|{unit}}}", group=name)
        doc.raw('<div class="bar"></div>')
        doc.add(f"{{result|{value}}}", *([f"{{flag|{flag}}}"] if flag else []), tag="div", css="value", group=name)
        doc.raw("</div>")

    doc.add("Blood count", tag="h2")
    doc.raw('<div class="cards">')
    card("White blood cells", "12.9", "High", "K/uL", "4.0 - 11.0")
    card("Hemoglobin", "9.8", "Low", "g/dL", "12.0 - 15.5")
    card("Hematocrit", "30.1", "Low", "%", "36.0 - 46.0")
    card("Platelets", "262", "", "K/uL", "150 - 400")
    doc.raw("</div>")
    doc.add("Kidneys and sugar", tag="h2")
    doc.raw('<div class="cards">')
    card("Creatinine", "1.42", "High", "mg/dL", "0.50 - 1.10")
    card("Potassium", "5.6", "High", "mmol/L", "3.5 - 5.1")
    card("Hemoglobin A1C", "8.3", "High", "%", "<5.7")
    doc.raw("</div>")
    doc.next_page(1, 2)

    doc.add("Past results", tag="h2")
    doc.raw("<table>")
    doc.add("Test", "{date|Mar 16, 2026}", "{date|Sep 2, 2025}", "{date|Mar 4, 2025}", tag="tr")
    for name, *values in [
        ("Creatinine", "1.42", "1.18", "0.97"),
        ("Potassium", "5.6", "4.4", "4.1"),
        ("Hemoglobin A1C", "8.3", "7.9", "7.1"),
    ]:
        doc.add(f"{{test|{name}}}", *(f"{{result|{value}}}" for value in values), tag="tr")
    doc.raw("</table>")
    doc.add("Comment from your care team", tag="h2")
    doc.add("Your {test|potassium} is high. {negation|Do not} use salt substitutes. We will repeat this test in {duration|1 week}.")
    doc.save("month_first")


# Papers that a person writes in Google Docs or Word


class OfficePage:
    """Writes HTML that Google Docs and Word can open. A person or a tool saves it there as a PDF.

    So this script cannot make the PDF. It only stops if the PDF has another number of pages. After a
    change, look at the PDF: the program decides where a page ends, and `next_page` must say the same.
    The marks of a list are text in these PDFs, so they are in the answers."""

    BULLETS = ["\u25cf", "\u25cb"]

    def __init__(self, name):
        self.name = name
        self.answers = Answers()
        self.answers.page()
        self.source = []

    def html(self, markup):
        text = html.escape(plain(markup)).replace("\n", "<br>")
        return re.sub("([\u00b2\u00b3\u2076\u2079])", lambda raised: f"<sup>{unicodedata.normalize('NFKC', raised[1])}</sup>", text)

    def add(self, markup, tag="p", **options):
        self.answers.add(Part([Cell(markup)], **options))
        self.source.append(f"<{tag}>{self.html(markup)}</{tag}>")

    def items(self, *items, numbered=False, warning=False):
        """A list. An item can be a tuple: its text, and the items below it."""

        def write(items, level):
            rows = []
            for number, item in enumerate(items, 1):
                text, below = item if isinstance(item, tuple) else (item, [])
                mark = f"{number}." if numbered else self.BULLETS[level]
                self.answers.add(Part([Cell(f"{{list_mark|{mark}}} {text}" if numbered else f"{mark} {text}")], warning=warning))
                rows.append(f"<li>{self.html(text)}{write(below, level + 1) if below else ''}</li>")
            tag = "ol" if numbered else "ul"
            return f"<{tag}>{''.join(rows)}</{tag}>"

        self.source.append(write(items, 0))

    def table(self, widths, *rows):
        lines = []
        for row in rows:
            cells = [cell if isinstance(cell, Cell) else Cell(cell) for cell in row]
            self.answers.add(Part(cells))
            lines.append("".join(f'<td width="{width}">{self.html(cell.markup)}</td>' for width, cell in zip(widths, cells, strict=True)))
        self.source.append(f'<table border="1">{"".join(f"<tr>{line}</tr>" for line in lines)}</table>')

    def next_page(self):
        self.answers.page()

    def save(self, date_order):
        page = f"<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{self.name}</title></head><body>\n" + "\n".join(self.source) + "\n</body></html>\n"
        (OUTPUT / f"{self.name}.html").write_text(page, encoding="utf-8", newline="\n")
        self.answers.write(self.name, date_order)
        count = len(re.findall(rb"/Type /Page\n", (OUTPUT / f"{self.name}.pdf").read_bytes()))
        if count != len(self.answers.pages):
            raise SystemExit(f"{self.name}: save the HTML as a PDF again. It has {count} pages, not {len(self.answers.pages)}")


# Discharge instructions that a nurse typed


def typed_summary():
    doc = OfficePage("typed-summary")
    doc.add(INVENTED)
    doc.add("Going Home After Your Pneumonia", tag="h1")
    doc.add("{label|Patient:} Jane Doe\n{label|Date of birth:} {date|March 9, 1951}\n{label|Went home:} {date|11/18/2026}")
    doc.add("What you need to know", tag="h2")
    doc.add("You had an infection in your left lung. Your {label|oxygen level} is now {vital_sign|94%} {negation|without} extra oxygen. Your {test|white blood cells} went down from {result|16.2 x 10\u00b3/\u00b5L} to {result|9.1 x 10\u00b3/\u00b5L}.")
    doc.add("Medicines", tag="h2")
    doc.table(
        [130, 90, 160, 110],
        ["Medicine", "How much", "When", "Why"],
        ["{status|NEW}\n{medicine|Amoxicillin-clavulanate} {dose|875 mg/125 mg}", "{dose|1 tablet}", "{frequency|Every 12 hours} for {duration|5 more days}. Last dose: {date|11/23/2026}", "Lung infection"],
        ["{status|NEW}\n{medicine|Albuterol} inhaler {dose|90 mcg}", "{dose|1\u20132 puffs}", "{frequency|Every 4\u20136 hours as needed}", "Wheezing or trouble breathing"],
        ["{status|CHANGED}\n{medicine|Lisinopril} {dose|10 mg}", "{dose|\u00bd tablet} ({dose|5 mg})", "{frequency|Once a day}, in the morning", "Blood pressure"],
        ["{status|STOP}\n{medicine|Ibuprofen} {dose|600 mg}", "", "", "It can hurt your kidneys"],
    )
    doc.add("What to do at home", tag="h2")
    doc.items(
        "Drink {limit|6 to 8 glasses} of water a day.",
        ("Use the breathing device:", ["{dose|10 slow breaths}, {frequency|every hour while awake}", "{negation|Do not} blow into it. Breathe in."]),
        "{negation|Do not} smoke, and {negation|do not} let others smoke near you.",
    )
    doc.add("If you feel short of breath", tag="h2")
    doc.items("Sit up and rest for {duration|5 minutes}.", "Take {dose|2 puffs} of {medicine|albuterol}.", "Call us at {phone|555-0184} if it does {negation|not} help.", numbered=True)
    doc.add("{heading|Call 911 if:}", tag="h2")
    doc.items("Your lips look blue or gray", "Your oxygen level is {limit|\u2264 88%}", "You {negation|cannot} say a full sentence", warning=True)
    doc.next_page()
    doc.add("{heading|Call your clinic if:}", tag="h2")
    doc.items("You have a fever of {limit|\u2265 100.4 \u00b0F}", "You cough up blood", warning=True)
    doc.add("{label|Next visit:} Dr. Alex Sample, {date|11/25/2026} at {time|1:30 PM}. {label|Chest X-ray:} in {relative_date|6 weeks}.")
    doc.save("month_first")


# A letter with results that a clinic typed


def typed_results():
    doc = OfficePage("typed-results")
    doc.add(INVENTED)
    doc.add("Example Valley Clinic\nPhone: {phone|555-0190}")
    doc.add("{date|October 6, 2026}")
    doc.add("Dear John Doe,")
    doc.add("Here are the results of the blood test from {date|October 1, 2026}. Please bring this letter to your next visit.")
    doc.table(
        [150, 90, 100, 120],
        ["Test", "Your result", "Normal range", "What it means"],
        ["{test|White blood cells}", "{result|11.8 x 10\u00b3/\u00b5L} {flag|(high)}", "{range|4.0\u201311.0}", "These cells fight infection."],
        ["{test|Red blood cells}", "{result|4.6 x 10\u2076/\u00b5L}", "{range|4.2\u20135.9}", "These cells carry oxygen."],
        ["{test|Platelets}", "{result|148 x 10\u2079/L} {flag|(low)}", "{range|150\u2013400}", "These cells help blood to clot."],
        ["{test|Hemoglobin A1C}", "{result|7.4%} {flag|(high)}", "{range|less than 5.7%}", "Your average sugar over {duration|3 months}."],
        ["{test|Kidney function (eGFR)}", "{result|58 mL/min/1.73 m\u00b2} {flag|(low)}", "{range|\u2265 60}", "How well your kidneys clean the blood."],
        ["{test|Vitamin D}", "{result|22 ng/mL} {flag|(low)}", "{range|30\u2013100}", "It keeps your bones strong."],
    )
    doc.add("What to change", tag="h2")
    doc.items(
        "Take {medicine|metformin} {dose|500 mg}: {dose|1 tablet} {frequency|twice a day} with food. Before, you took {previous_dose|1 tablet} {previous_frequency|once a day}.",
        "Take {medicine|vitamin D3} {dose|2,000 units} {frequency|once a day}.",
        "{negation|Do not} take {medicine|naproxen} or {medicine|ibuprofen}.",
        numbered=True,
    )
    doc.add("We will repeat the kidney test in {duration|3 months}. You do {negation|not} need to fast.")
    doc.add("Sincerely,\nDr. Robin Example")
    doc.save("none")


OUTPUT.mkdir(exist_ok=True)
summary_prose()
summary_table()
summary_columns()
lab_table()
lab_fixed_width()
lab_panels()
going_home_form()
mixed_pages()
locked()
portal_summary()
portal_results()
typed_summary()
typed_results()
