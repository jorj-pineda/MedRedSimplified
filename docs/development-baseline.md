# Baseline on the development documents

Recorded on December 27, 2026, on an M1 Mac. The first record used the reader at commit `a1f4443`. The numbers below include the [fixes](#fixed) since then.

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
| `going-home-form` | 50 | 44 | 2 | 4 | 0 | 0 | 0 | 0 | 4 of 27 | 0 of 23 |
| `mixed-pages` | 30 | 27 | 0 | 0 | 0 | 0 | 3 | 25 | 1 of 15 | 0 of 14 |
| **All** | **638** | **597** | **5** | **26** | **7** | **0** | **3** | **25** | **11 of 242** | **5 of 226** |

`locked` needs a password, and the app refuses it as it must.

- **Found:** the exact text, with the medicine, test, label, or heading that it belongs to.
- **Mixed:** the nearest name is still the right one, but other cells stand in between.
- **Lost:** the exact text, but not beside the whole name that it belongs to, or without its table column.
- **Split:** the value itself is in two pieces, with other cells in between.
- **Missing:** the app does not show the value. There are 3, all in the new dose over a covered one. The app shows `�` instead.
- **Extra words:** words that the app shows and the page does not. All 25 are a `�`.
- **Parts** are headings, paragraphs, and table rows. The order counts only parts that are whole and appear once on their page.

Of the 41 values that are mixed, lost, split, or missing, the app marks 40 for the person who reads. 26 stand in lab rows with a wrapped name or unit, 6 in rows of a filled form, 5 in the table of times, and 3 belong to the new dose over a covered one. The report counts 7 of them as "no mark", because it does not look for the outline around a value in two pieces. **The other one has no mark.** It is a goal in a sentence below the table, and the report looks for the test on the same line.

**Unread areas.** The expected answers have 8. The reader marks all of them. The app tells about all of them: both scanned pages, the old dose, the white text, the picture, and 3 boxes that a pen checked or left empty. It puts a dashed outline around each on the page image, except on the two scanned pages, where the app has no text and shows another note. The other 24 values of the set are inside these areas, so the table leaves them out.

**Dates.** The note about the order of day and month was right for all 35 numeric dates.

**Highlights.** Of 380 values that the app could highlight, it highlights 339. It calls 3 not clear and leaves 35 plain. The other 3 are the missing ones.

## Fixed

- **An old dose under a white box was shown as if it were current** (`mixed-pages`, page 1). The page says `Warfarin 2 mg tablet. Take 1 tablet every evening.`, printed over `7.5 mg tablet. Take 2 tablets every evening.` The app now shows `CONTINUE: Warfarin � � � � � � � �`, and a note that explains the symbol and says to check the original page. The new dose is hidden too, because the reader cannot always read all of its digits.
- **A table of times lost its columns without a word** (`summary-table`, page 2). `Sertraline 50 mg`, with `1½ tablets` under Bedtime, becomes `Sertraline 50 mg 1½ tablets` below a line that starts with `Medicine Morning Noon`. This affects 5 doses. The text is still like that, but the app now puts a dashed outline around the table on the page image, says to check it there, and keeps its rows in English. It does so for a table with times or days as headings if a cell is empty. The report lists this area as marked for no reason, because the reader can read each word.
- **Filled fields stood apart from their labels without a word** (`going-home-form`, page 1). The app shows `Medicine: How much:`, then `Amoxicillin`, then `875 mg` on their own lines. This affects 6 values: how much of 2 medicines to take, how often, and until when. The text is still like that, because the place of a field does not prove which label it belongs to. Two attempts to join them put a medicine after `Allergies:` or `Stop:` in other forms. But the app now puts a dashed outline around each such row on the page image, and says to check it there. The report lists these 4 areas as marked for no reason, because the reader can read each word.
- **A check box came on the line after its instruction** (`going-home-form`, page 1). So `☑` stood right above the next instruction, and a person could match it with the wrong one. The box now comes on the line before its instruction, as on the page. This affected 4 values. A box on the right of its text, or between two texts, still comes after them. The app also has a general note about check boxes.
- **Test names and units that wrap were cut in half without a word** (`lab-fixed-width`). `CREATININE, RANDOM URINE` becomes `CREATININE, RANDOM 92 mg/dL 20-320 105`, with `URINE` on the next line. This affects 4 tests with 17 values, and 3 units. One of the units also stands between hemoglobin A1C and 2 of its values. The text is still like that, because `URINE` could also be the heading of the next rows. But the app now puts a dashed outline around each such row and the lines below it on the page image, and says to check it there. It does so only below a heading such as `TEST RESULT`, only if the next word has no room in the column, and not if most results have a line below them. The report lists these 6 areas as marked for no reason, because the reader can read each word. A heading right below a long name, without more space and in the same letters, gets an outline too. The same kind of row in `lab-table` is right, because that PDF stores each cell as a whole.
- **Two tables side by side were mixed row by row without a word** (`lab-panels`). The app shows `HDL cholesterol 44 mg/dL >39 Free T4 0.9 ng/dL 0.8-1.8` as one line. Each result still follows its own test, so all values count as found. The text is still like that: an attempt to give each table its own lines ([#55](https://github.com/jorj-pineda/MedRedSimplified/pull/55)) cut the rows of a table further down in half, and it took `twice` away from the `daily` on the next line. But the app now puts a dashed outline around both tables on the page image, and says to check them there. It does so only if the headings name the tests twice in the same way, such as `Test Result Units Range Test Result Units Range`. The report lists this area as marked for no reason, because the reader can read each word.
- **Two clear limits were called not clear** (`summary-columns` and `summary-prose`, page 2). `Blood sugar below 54 mg/dL that does not rise` stands under "Call 911", and the word `that` after the unit kept it without an explanation. `less than 2,000 mg` of salt was not clear because of the limit in the next sentence.
- **Common values were called not clear**: `10:20 AM` below the heading `Time`, the unit `Thousand/uL` in a column of its own, and the kidney result `>90` with `mL/min/` beside it and `1.73 m2` on the next line.
- **White text on a white page was shown as normal text** (`mixed-pages`, page 4). The app now shows a `�` for each word of `Internal note: patient may take ibuprofen 800 mg TID`.
- **An instruction in a picture was left out without a word** (`mixed-pages`, page 4). The label says `Do not crush or chew.` The app cannot read it, but now a note says that it could not read some parts of the page, and the picture has a dashed outline on the page image.

## Problems, worst first

No known problem of these documents is silent, except the goal below the table of [the results](#results).

1. **Two clear values are called not clear.** The app has no explanation for `2 times in a row`. It also marks `2 liters` in `Limit fluids to 2 liters a day`. A rule for such limits was dropped: it turned `DO NOT` above `LIMIT FLUIDS TO 2 LITERS` into "no más de 2", and it hid the explanation of `daily` in `Limit total daily dose to 3000 mg`. The third value that it calls not clear is right: `Warfarin` in front of the new dose that it cannot read.
2. **Results in words have no highlight**, such as `Detected`, `TRACE`, and `pending`. Neither has the medicine `Potassium chloride`. Of the 35 plain values, 17 are units that stand apart from their number.
3. **A logo counts as an unread area** (`lab-panels`). The app says that it could not read some parts of the page, and puts a dashed outline around the logo. If many pages have such a note for no reason, people may stop reading it.

## What this does not show

- The report covers the text on the screen, its highlights, and the date notes. It does not check translations, checklists, OCR, the place of each highlight, or explanations other than those of dates.
- A value counts as found if its exact text is on the right page beside the right name. If the text is there twice, the report can choose the wrong one.
- All documents come from two programs, ReportLab and Typst. Real hospital software can store text in other ways. No document has a visible font with wrong letters behind it, turned pages, or handwriting.
- Nobody has recorded these numbers on Windows.
