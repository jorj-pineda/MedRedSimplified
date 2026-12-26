# Baseline on the development documents

Recorded on December 26, 2026, on an M1 Mac. The first record used the reader at commit `a1f4443`. The numbers below include the first fix since then, which [hides text that the page does not clearly show](#fixed).

**These are development cases, not evidence for a release.** The nine documents are [invented](../tests/development/README.md), few, and open to everyone who works on the reader. A good number here says nothing about real documents. Only the [evaluation protocol](evaluation.md) can qualify a release.

## Run it

From `src-tauri/`, after the setup in [AGENTS.md](../AGENTS.md#building-and-testing):

```bash
cargo test --locked --bin medred-simplified development -- --nocapture
```

It takes about 3 seconds after the build, and gives the same report each time. It opens each PDF as the app does, in the separate process, and compares the text on the screen with the expected answers. It then lists every problem with its page. CI runs it too, but the test fails only if something breaks that works today.

## Results

| Document | Values | Found | Mixed | Lost | Split | Wrong | Missing | Extra words | Parts broken up | Parts out of order |
|---|---|---|---|---|---|---|---|---|---|---|
| `summary-prose` | 136 | 136 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 48 | 0 of 48 |
| `summary-table` | 76 | 71 | 0 | 5 | 0 | 0 | 0 | 0 | 0 of 31 | 0 of 31 |
| `summary-columns` | 64 | 64 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 31 | 0 of 31 |
| `lab-table` | 95 | 95 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 32 | 0 of 30 |
| `lab-fixed-width` | 129 | 102 | 3 | 17 | 7 | 0 | 0 | 0 | 6 of 39 | 0 of 32 |
| `lab-panels` | 58 | 58 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 19 | 5 of 17 |
| `going-home-form` | 50 | 40 | 2 | 8 | 0 | 0 | 0 | 0 | 4 of 27 | 0 of 23 |
| `mixed-pages` | 30 | 27 | 0 | 0 | 0 | 0 | 3 | 25 | 1 of 15 | 0 of 14 |
| **All** | **638** | **593** | **5** | **30** | **7** | **0** | **3** | **25** | **11 of 242** | **5 of 226** |

`locked` needs a password, and the app refuses it as it must.

- **Found:** the exact text, with the medicine, test, label, or heading that it belongs to.
- **Mixed:** the nearest name is still the right one, but other cells stand in between.
- **Lost:** the exact text, but not beside the whole name that it belongs to, or without its table column.
- **Split:** the value itself is in two pieces, with other cells in between.
- **Missing:** the app does not show the value. There are 3, all in a new dose over a covered one, and a `�` stands in the place of each.
- **Extra words:** words that the app shows and the page does not. All 25 are a `�`.
- **Parts** are headings, paragraphs, and table rows. The order counts only parts that are whole and appear once on their page.

Of the 45 values that are mixed, lost, split, or missing, the app marks 7 for the person who reads. 4 are check boxes, which have a general note, and 3 belong to the new dose over a covered one. **The other 38 have no mark.**

**Unread areas.** The expected answers have 8. The reader marks all of them. The app tells about 7: both scanned pages, the old dose, the white text, and 3 boxes that a pen checked or left empty. It says nothing about the picture. It tells about the boxes only because the same page also has typed boxes, such as `[X]`. The other 24 values of the set are inside these areas, so the table leaves them out.

**Dates.** The note about the order of day and month was right for all 35 numeric dates.

**Highlights.** Of 377 values that the app could highlight, it highlights 332. It calls 10 not clear and leaves 35 plain.

## Fixed

- **An old dose under a white box was shown as if it were current** (`mixed-pages`, page 1). The page says `Warfarin 2 mg tablet. Take 1 tablet every evening.`, printed over `7.5 mg tablet. Take 2 tablets every evening.` The app now shows `CONTINUE: Warfarin � � � � � � � �`, and a note that explains the symbol and says to check the original page. The new text comes after the page number, and is a row of `�` too. The app leaves it out, because it can read new text wrongly when that stands on old text.
- **White text on a white page was shown as normal text** (`mixed-pages`, page 4). The app now shows a `�` for each word of `Internal note: patient may take ibuprofen 800 mg TID`.

## Problems, worst first

### Silent: wrong or missing, and the app shows no mark

1. **An instruction in a picture is left out** (`mixed-pages`, page 4). The label says `Do not crush or chew.` The reader marks the picture, but the app does not say that it skipped something.
2. **A table of times loses its columns** (`summary-table`, page 2). `Sertraline 50 mg`, with `1½ tablets` under Bedtime, becomes `Sertraline 50 mg 1½ tablets` below a line that starts with `Medicine Morning Noon`. This affects 5 doses. Nothing tells when to take them.
3. **Test names and units that wrap are cut in half** (`lab-fixed-width`). `CREATININE, RANDOM URINE` becomes `CREATININE, RANDOM 92 mg/dL 20-320 105`, with `URINE` on the next line. This affects 4 tests with 17 values, and 3 units. The unit in two pieces also stands between hemoglobin A1C and 3 of its values. The same kind of row in `lab-table` is right, because that PDF stores each cell as a whole.
4. **Filled fields stand apart from their labels** (`going-home-form`, page 1). The app shows `Medicine: How much:`, then `Amoxicillin`, then `875 mg` on their own lines. This affects 6 values: how much of 2 medicines to take, how often, and until when. It is a [known limit](../tests/fixtures/README.md#what-the-reader-got-wrong-before).
5. **Two tables side by side are mixed row by row** (`lab-panels`). The app shows `HDL cholesterol 44 mg/dL >39 Free T4 0.9 ng/dL 0.8-1.8` as one line. Each result still follows its own test, so all values count as found.

### With a mark, or less harmful

6. **A check box comes on the line after its instruction** (`going-home-form`, page 1). The app has a general note about check boxes, but `☑` stands between two instructions. A person can match it with the wrong one.
7. **Clear values are called not clear**, among them `below 54 mg/dL` under "Call 911", and `less than 2,000 mg` of salt.
8. **Results in words have no highlight**, such as `Detected`, `TRACE`, and `pending`. Neither has the medicine `Potassium chloride`. Of the 35 plain values, 17 are units that stand apart from their number.
9. **A logo counts as an unread area** (`lab-panels`). This matters only when the app starts to show these areas.

## What this does not show

- The report covers the text on the screen, its highlights, and the date notes. It does not check translations, checklists, OCR, the place of each highlight, or explanations other than those of dates.
- A value counts as found if its exact text is on the right page beside the right name. If the text is there twice, the report can choose the wrong one.
- All documents come from two programs, ReportLab and Typst. Real hospital software can store text in other ways. No document has a visible font with wrong letters behind it, turned pages, or handwriting.
- Nobody has recorded these numbers on Windows.
