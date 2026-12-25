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
