# Synthetic test documents

Every name, date, and result in this folder is invented. Never add a real document.

`scripts/make-fixtures.py` writes all of these files. Do not edit them by hand.

| File | Content |
|---|---|
| `*.pdf` | The document, with a text layer |
| `*.txt` | The expected text, one line for each printed line |
| `*.json` | The expected values, checklist items, and lab results |
| `scans/*.png` | Each page as a fake scan at 150 dots per inch: clean, tilted by 3 degrees, and with noise. `blank.png` has no text. |

In the JSON files:

- `page` and `line` count from 1. `line` is a line of the `.txt` file.
- `start` counts characters from 0 within that line.
- `text` is the exact source text. An extracted value must match it character for character.
- `date_order` is `month_first` when the document settles the order of its dates. It is `ambiguous` when nothing in the document does.
  It is `none` when the document has no dates.
- `☑` and `☐` at the start of a line stand for a checked box and an empty one.
- A checklist item lists every line that it covers.

## Hard cases

| Case | Example |
|---|---|
| Decimal doses | `0.5 mg`, `0.125 mg` |
| Fraction with an equal dose | `1/2 tablet (12.5 mg)` |
| Thousands separator | `3,000 mg` |
| Abbreviated frequencies | `TID`, `BID`, `QHS` |
| "Once" in Spanish output | `once daily` |
| Negations | `Do not stop taking apixaban unless your doctor tells you to` |
| Instruction that wraps to a second line | The apixaban warning |
| Relative dates | `2 weeks` |
| Date order that the document settles | `03/04/2026` beside `03/16/2026` in the discharge summary |
| Date order that stays ambiguous | `03/04/2026` in the lab report |
| Comparison signs | `<0.01`, `>60` |
| Trailing zero | `0.90` |
| Printed flags | `H`, `L` |
| Table drawn one column at a time | `lab-columns.pdf`, with three results that have no flag. The later columns stand 1.5 points lower. |
| Raised fraction | `1/2` in `raised-fractions.pdf`, drawn around a slash and as a stack with a bar |
| Raised fraction right after a whole number | `1 1/2 tablets`, which must not become `11/2` |
| Fraction as one character | `1½ tablets` |
| Filled form fields | The medicine, dose, frequency, and date in `form-fields.pdf` |
| Check boxes | One checked instruction and one that is not checked |

## What the reader got wrong before

Recorded on December 24, 2026, before the reader used positions. The page image was right in every case. The app showed only the note it puts on every page, that text may be missing or out of order.

| Document | What the page shows | What the reader extracted then |
|---|---|---|
| `lab-columns` | `TSH 0.21 L uIU/mL 0.40-4.50` in one row | Each cell on its own line, one column after another. The three flags followed each other, so nothing showed which test each one belongs to. |
| `raised-fractions` | `take 1 1/2 tablets` | `take 11`, then `/2 tablets` on the next line |
| `raised-fractions` | `take 1/2 tablet`, around a slash | `take 1`, then `/2 tablet` on the next line |
| `raised-fractions` | `take 1/2 tablet`, as a stack | `take 1`, then `2`, then `tablet` |
| `form-fields` | `How much: 10 mg` | `How much:` |
| `form-fields` | An empty box beside `Stay in bed for 3 days.` | The instruction, with no sign that it does not apply |

The tests in [pdf.rs](../../src-tauri/crates/extraction/tests/pdf.rs) now check the text of all three documents. The table in `lab-columns` still comes out in the same way.

In `raised-fractions`, the stacked `1/2` is now `�`, because its position does not prove that it is a fraction. In `form-fields`, each value now follows its label. Each box is on its own line after the text of its row, because its position does not prove which instruction it belongs to. The `.txt` file shows what a person reads.

## Layouts that can still go wrong

- The rows of a table that is drawn one column at a time are not put back together. Most cells are on lines of their own, but PDFium can join some neighbors. The text cannot show which cells belong together. One test with results in two units looks the same as two tests, and `Not detected` on two lines looks like two results. Joining the rows needs other evidence, such as the lines around them.
- A raised digit is not recognized if it is as large as the number before it, or if it stands less than a fifth of the text size higher. Then 10³ becomes `103`, without a warning.
- A digit that stands higher than its number can be read as part of a fraction, so the date `11/2/2026` can become `1 1/2/2026`. This needs one raised digit inside the month or the day.
- In steeply slanted text, a slightly smaller digit can become a raised one, so `10` can become `1⁰`.
- If the PDF draws two columns row by row, PDFium joins them into one line, and the reader cannot tell.
- Digits stacked above each other become `�` when other text stands at a height between them, as it does beside a fraction with a bar. Without such text, or if a character touches the digits, as in `12.5`, they stay two separate numbers, because compact lines can be just as close. Much larger text in another column, such as a heading, can also turn two compact numbers into `�`.
- A value goes on the line of its label only right after a label with a colon, such as `How much:`. It then ends that line, and the text after it starts a new one. Everything else gets a line of its own: a value inside a sentence, as in `Take [10] mg`, with a label on its right, or with a label without a colon. It also does if another field, a drawn line, an empty line to write on, or a wide space stands between them, or if text right above the field can be its label. A misleading form can still get past these rules, for example if the label of a value stands higher above it. So the value also gets the mark `may_be_apart`, and the app does not translate that line.
- A form field gives its stored value, and a list gives the label of the chosen entry. A damaged or misleading PDF can draw something else.
- Typed notes, stamps, and signature fields become `�`.
- In text that is stored sideways or upside down, or slopes by more than about 3 degrees, a raised digit can move to its own line, also beside a slanted stamp, so 10³ becomes `10` and `3`.
- **A dose can stand beside the wrong medicine if two columns or boxes stand side by side,** also on a straight page. PDFium joins text on the same line if the PDF draws one piece right after the other. The app keeps the text joined, and marks a word as `may_be_apart` if two boxes that have room for more than one row, with a clear space between them, or a line between two rows seem to separate it from the word before. Large table cells with a space between them look the same and also get the mark. There is no mark for columns without boxes. It can also be missing for boxes that stand close together, touch a frame around them, or have wide round corners or sides made of short pieces. The app does not read clipping, so invisible lines can add a mark.
- **A dose can also stand beside the wrong medicine if the text layer does not match the page.** Examples are close rows whose doses stand almost half a row too low, and crooked pages where each word slopes differently by about 1 degree and the columns are far apart.
- PDFium leaves out a line that repeats a line near it if the lines are close or the page is slightly crooked. The app keeps such a line. In very narrow text that slopes by about 25 degrees, two equal digits that are drawn one by one can still become one. Two copies closer than half the text size count as one bold text or its shadow. If the shadow is stored after the whole line, the reader gives the words twice, such as `Take Take`. A number that would become `1515` or `15 15` becomes `�` instead. This does not work if the shadow is farther away than three tenths of the text size.
- PDFium joins words that stand closer together than a normal space, so `Take 10 mg` can become `Take10mg`, and `5 5` can become `55`. The app does not add a space, because a wrong one could split a dose. It gives the word the mark `may_be_apart` if a gap inside is wider than the usual one of the line by about a tenth of the text size. The mark is missing for narrower gaps, between single letters such as `M W F`, for `5 5` or `5 mg` alone on a line, and if the PDF rounds the place of each letter to steps of about 6% to 24% of the text size. By chance, some gaps look like such steps, for example 1 or 1.2 points in Courier of size 10, or gaps in a line that has only digits. It is also missing if a spaced-out heading stands on the same line, and right after characters that the PDF names in another way (`/ActualText`). A word or number with uneven room between its letters can also get the mark, such as `WAVE` alone on a line, a spaced-out word of two letters, or a line whose letters the PDF rounds twice.
- `Page.unread` lists places where the page shows something that its text does not tell, comments that a reader program added, and text that is covered, very pale, or crossed out. It can miss marks smaller than about 6 points, characters that are only partly covered, empty or filled check boxes that share a corner with a longer line or with each other, dashed lines along text, upright lines through a list, short lines that only touch the top or the foot of letters, lines that the PDF stores as a thin filled shape and that slope across the text, lines through text of 24 points or more that is also three times as large as the small text of the page, slashes and scribbles through a filled-in form field, pen lines made of very short level and upright steps, a wide see-through marker along the text, which looks like a highlighter, small marks right beside a very wide line, lines that touch the frame of a tilted stamp but do not go through its middle, or run along its sides, and text in a picture that the PDF also stores wrongly. A line drawn by a scanner through text is not found. Logos and other drawings are listed too, with the text that their lines run through, and so are empty boxes that stand alone and look like a check box. A security background of thin slanted lines behind the text counts as crossed out. If hundreds of lines cross the text on every page of a very long document, its last pages each count as one unread area. A check cannot tell what a mark means.
- Words that the page covers or prints very pale become `�`. If other text stands in the same place, the reader draws the page again without each piece of text. If the page looks the same, nobody can see that piece. PDFium does not read a letter that stands on the same letter of other text, so a `25` on a white box over a `15` can become `2`. Because of that, the reader does not try to give the new text. The old text, the text on it, and the text right beside it become `�`, and `Page.unread` lists the place. So the reader also hides a new dose that a person can read well. A copy of the same text in the same place, such as for bold letters, stays. There are exceptions. If the page shows a digit and another letter of about the same size on each other, both words become `�`. A new digit on an old dose stays on a line of its own if it is at least one and a half times as large, or much higher or lower than the old one. The same can happen if the old dose is bold because the PDF draws it twice. An old word stays if it stands a little beside the new text and a part of each of its letters looks out, or if a picture or lines cover it instead of a plain box. If the page covers all of its text, as some scans do, the text counts as hidden instead.
