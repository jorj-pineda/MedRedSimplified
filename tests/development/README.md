# Development documents

Thirteen invented documents that look as if different hospitals and programs made them. They show where the reader is right and wrong today. Use them to find problems and to try changes.

- Every name, place, date, and result is invented. Never add a real document.
- These are development cases. Anyone can look at them, so they are not evidence for a release. See [the evaluation protocol](../../docs/evaluation.md).
- Do not change a document or an expected answer to make the reader look better or worse.

`scripts/make-development-documents.py` writes all of these files. Do not edit them by hand. Two of them need a browser, and `uvx playwright@1.62.0 install chromium-headless-shell` downloads it once. See [the baseline](../../docs/development-baseline.md) for the command that runs the reader on them, and for the results.

| Document | Pages | Made with | What it holds |
|---|---|---|---|
| `summary-prose` | 3 | ReportLab, Times | Medicines in sentences, a header and a footer, an instruction that goes on over a page break, two urgent lists |
| `summary-table` | 2 | Typst, Libertinus Serif | A table of medicines with NEW, CHANGED, CONTINUE and STOP, a table of times with empty cells, an urgent list in a box |
| `summary-columns` | 2 | ReportLab, Bitstream Vera | Two columns, and two boxes side by side with different urgency |
| `lab-table` | 2 | Typst, New Computer Modern | Names, units and ranges that wrap, raised digits, printed flags, dates with an unclear order |
| `lab-fixed-width` | 2 | ReportLab, Courier | Characters in fixed columns, previous results, names and units that wrap |
| `lab-panels` | 1 | ReportLab, Helvetica | Two result tables side by side, drawn one row at a time, on a wide page. Dates with the day first. |
| `going-home-form` | 2 | ReportLab, Helvetica | Filled form fields, check boxes as fields, as drawings and as typed characters, raised fractions |
| `mixed-pages` | 4 | ReportLab, Helvetica | A scanned page, a scanned page with wrong hidden text, a covered dose, white text, a picture of a label |
| `locked` | 1 | ReportLab, Helvetica | Needs a password. The reader must refuse it. |
| `portal-summary` | 3 | Chromium, Bitstream Vera | A visit summary printed from a patient website: medicines in two columns, a table of times with tall rows and empty cells, visits, a warning box |
| `portal-results` | 2 | Chromium, Bitstream Vera | Results printed from a patient website: a card for each test with a colored bar, and a table of past results |
| `typed-summary` | 2 | Google Docs, Arial | Discharge instructions that a person typed: a table of medicines with narrow columns, lists inside lists, numbered steps, raised digits |
| `typed-results` | 1 | Google Docs, Arial | A letter with a table of results, raised digits, and changes to medicines |

## Save the typed documents again

The script writes `typed-summary` and `typed-results` as HTML with their answers, but it cannot make their PDFs. After a change to one of them:

1. Upload the HTML file to Google Drive, and open it with Google Docs.
2. Download it as a PDF, and replace the old one here.
3. Look at the PDF. If a page ends in another place, move `next_page` in the script.
4. Run the script again. It stops if the number of pages is wrong.

Microsoft Word can open the same HTML files. A PDF that Word saves from them would be a useful new document.

## Expected answers

Each `.json` file comes from the same source as its PDF, and never from what the reader found.

- `refused` is the error that the reader must give, or `null`.
- `date_order` is `month_first`, `day_first`, `ambiguous`, or `none`, as in the [fixtures](../fixtures/README.md).
- `pages` has `parts` and `unread` for each page.
  - `parts` is the text in reading order. A part is a heading, a paragraph, or a table row. It has no line breaks, and no bullet that the program drew as a shape. A table row is read cell by cell, so a cell that wraps comes before the next cell.
  - `unread` lists the areas that the reader must mark because their text is not reliable. The sides are in points from the bottom-left corner of the page.
- `values` lists every clinical value.
  - `page` and `part` count from 1. `start` counts characters from 0 within the part. `text` is exactly what the page shows, with a space for a line break.
  - `of` is what the value belongs to, as a position in `values` that counts from 0. `of_text` repeats its text. A dose belongs to a medicine, a flag to a test, a warning to its heading, and a box to its instruction.
  - `column` names the table column of a value in the table of times, where empty cells hide it.
  - `region` is the position in `unread` of the area that holds the value.
