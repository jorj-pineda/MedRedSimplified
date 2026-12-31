# Baseline on the development documents

Recorded on December 31, 2026, on an M1 Mac. The first record used the reader at commit `a1f4443`. The numbers below include the [fixes](#fixed) since then.

**These are development cases, not evidence for a release.** The thirteen documents are [invented](../tests/development/README.md), few, and open to everyone who works on the reader. A good number here says nothing about real documents. Only the [evaluation protocol](evaluation.md) can qualify a release.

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
| `portal-summary` | 96 | 91 | 0 | 5 | 0 | 0 | 0 | 0 | 0 of 39 | 3 of 38 |
| `portal-results` | 69 | 69 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 37 | 2 of 35 |
| `typed-summary` | 61 | 54 | 0 | 6 | 0 | 0 | 1 | 2 | 1 of 29 | 0 of 28 |
| `typed-results` | 44 | 44 | 0 | 0 | 0 | 0 | 0 | 0 | 0 of 18 | 0 of 18 |
| **All** | **908** | **855** | **5** | **37** | **7** | **0** | **4** | **27** | **12 of 365** | **10 of 345** |

`locked` needs a password, and the app refuses it as it must.

- **Found:** the exact text, with the medicine, test, label, or heading that it belongs to.
- **Mixed:** the nearest name is still the right one, but other cells stand in between.
- **Lost:** the exact text, but not beside the whole name that it belongs to, or without its table column.
- **Split:** the value itself is in two pieces, with other cells in between.
- **Missing:** the app does not show the value. There are 4. Three are the new dose over a covered one, where the app shows `�` instead. The other is a medicine name that a narrow column cuts in two.
- **Extra words:** words that the app shows and the page does not. 25 are a `�`, and 2 are the halves of the cut name.
- **Parts** are headings, paragraphs, and table rows. The order counts only parts that are whole and appear once on their page.

Of the 53 values that are mixed, lost, split, or missing, the app marks 45 for the person who reads. 26 stand in lab rows with a wrapped name or unit, 6 in rows of a filled form, 10 in the two tables of times, and 3 belong to the new dose over a covered one. The report counts 7 of them as "no mark", because it does not look for the outline around a value in two pieces. **The other 8 have no mark.** One is a goal in a sentence below the table, and the report looks for the test on the same line. The other 7 are the medicine `Amoxicillin-clavulanate`, which Google Docs cuts into `Amoxicillin-clavulan` and `ate`, and the values of its row. They stand in the right order, and the app calls the first half not clear.

**Unread areas.** The expected answers have 8. The reader marks all of them. The app tells about all of them: both scanned pages, the old dose, the white text, the picture, and 3 boxes that a pen checked or left empty. It puts a dashed outline around each on the page image, except on the two scanned pages, where the app has no text and shows another note. The other 24 values of the set are inside these areas, so the table leaves them out.

**Dates.** The note about the order of day and month was right for 43 of 44 numeric dates. The other date has no note, because the app calls it not clear (see [the problems](#problems-worst-first)).

**Highlights.** Of 546 values that the app could highlight, it highlights 496. It calls 11 not clear and leaves 35 plain. The other 4 are the missing ones.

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

- **Two doses in neighboring columns were shown as one** (`portal-summary`, page 2). `1` under Morning and `½` under Bedtime became one highlighted dose, `1 ½`. The app now shows each number on its own and calls both not clear. The same happened with a number and a negative one, such as `5` and `-2`.
- **A table of times with long instructions had a mark on its first rows only** (`portal-summary`, page 2). The app took the lines of a tall cell for text below the table, so the `2` of lisinopril stood outside the outline without a word. Other tables of this kind had no outline at all. Now the outline goes around the whole table, if it has a column of instructions and its rows stand farther apart than the lines inside a cell. As with short rows, a list right below the table, such as `Pulse 74`, can get inside the outline if its numbers stand under a time.

- **Raised digits broke a result into three lines** (`typed-results` and `typed-summary`). `148 x 10⁹/L` became `148 x 10`, `9`, and `/L`, and the `9` looked like a clear value. Google Docs raises these digits higher than the programs of the older documents. The same rule now also keeps the number of a footnote beside its word.
- **The bullets and signs of Microsoft Office were empty boxes.** No development document shows this, because nobody has saved one in Word yet. Office can write the symbols of its fonts Symbol and Wingdings as private characters. So a bullet, or the `≥` in `≥ 100.4`, had no meaning for the app, and each bullet also caused the note about check boxes. The app now shows the symbols that people use most.

- **Values that wrap onto the next line were called not clear** (`portal-summary`, `typed-summary`, and `typed-results`). Examples are `metformin 1,000` above `mg tablet`, and `2 (two)` above `times daily`. This affected 5 values. The app now reads the two lines as one text if the page shows that they belong together: they start at the same place, stand as close as lines of a paragraph, have the same size, and the next word had no room on the first line. The next column shows that, or another line that is about as long. The second line must start with a small letter. The first line must also need more: it ends with a word such as `every`, or with a number whose unit comes next. Otherwise the second line can be another order, such as `daily weights` below `aspirin once`. Both parts then have the explanation of the whole value.
- **The number of a step could change the dose beside it.** No development document shows this. A large `1` right before a smaller `2 mg` became `12 mg`, and a `1` before a smaller `1/2 mg` became `1 1/2 mg`. If digits of two sizes touch, the app now shows `�` instead, and otherwise it keeps the two numbers apart. It takes a smaller fraction apart from the number before it only if the word after the fraction is small too, because `1 1/2 tablets` can also have a small fraction. In a few invented layouts, where the unit stands almost as low as the large number, `1` and `1 mg` still become `1¹ mg`, because a real raised digit looks the same.

## Problems, worst first

No known problem of these documents is silent, except the goal and the cut medicine name of [the results](#results).

1. **Clear values are called not clear.** There are 8. The app has no explanation for `2 times in a row`, and `over 3 months` is not clear to it on one line either. It also marks `2 liters` in `Limit fluids to 2 liters a day`. A rule for such limits was dropped: it turned `DO NOT` above `LIMIT FLUIDS TO 2 LITERS` into "no más de 2", and it hid the explanation of `daily` in `Limit total daily dose to 3000 mg`. In `portal-summary`, it does not take `Max daily amount: 10 mg` for one limit, and it marks a date below a `½`, and `Jul 30` and `Aug 19` where the month stands above the day. It still doubts a value that wraps if the next line starts with a number or a capital letter, if the first line can be a whole order, as in `once` above `daily`, or if no other line shows how wide the text is. That is why `once a` above `day` in `typed-results` is still not clear. Some of these doubts are the price of not joining text that may not belong together. The other three values that it calls not clear are right: `Warfarin` in front of the new dose that it cannot read, and the `1` and `½` above.
2. **Results in words have no highlight**, such as `Detected`, `TRACE`, and `pending`. Neither has the medicine `Potassium chloride`. Of the 35 plain values, 17 are units that stand apart from their number.
3. **A logo counts as an unread area** (`lab-panels`). The app says that it could not read some parts of the page, and puts a dashed outline around the logo. If many pages have such a note for no reason, people may stop reading it.

## What this does not show

- The report covers the text on the screen, its highlights, and the date notes. It does not check translations, checklists, OCR, the place of each highlight, or explanations other than those of dates.
- A value counts as found if its exact text is on the right page beside the right name. If the text is there twice, the report can choose the wrong one.
- All documents come from four programs: ReportLab, Typst, the browser Chromium, and Google Docs. None comes from Microsoft Word, although many clinics use it. The bullets that Chromium draws are shapes, so they are not in the text or in the expected answers. Real hospital software can store text in other ways. No document has a visible font with wrong letters behind it, turned pages, or handwriting.
- Nobody has recorded these numbers on Windows.
