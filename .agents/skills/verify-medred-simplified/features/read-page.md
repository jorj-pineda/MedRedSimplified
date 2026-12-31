# Read a page

The app shows the text of each page and marks amounts, dates, terms and medicines. Short explanations stand in parentheses beside the original words. A selected value gets a mark on the original page. The app warns about anything that it could not read.

## Sub-features

- `read-values`: shows every value exactly as written.
- `read-explanations`: explains terms such as `BID`, and says when the order of a date is not clear.
- `read-select`: marks the selected value on the original page.
- `read-pages`: goes to the next and the previous page.
- `read-unread`: warns about pages and areas that the app could not read.
- `read-more`: shows more notes about the page.

## How to get to it (user POV)

- Open a document. The first page appears.
- Press `Next page` or `Previous page` in a document with several pages.
- Press a marked value. Press it again, or press Escape, to remove the mark.
- Press `More about this page`.

## Driving it with verify.sh

Preconditions: no document is open.

- **Values.** Run `$V choose "Choose a PDF" discharge-summary.pdf`, then `$V ui wait "0.125 mg"`. Run `$V capture read-page/page-1`, `$V ui press "Next page"`, `$V ui wait "Page 2 of 2"`, then `$V capture read-page/page-2`. Together, the two pages have every value of `tests/fixtures/discharge-summary.json`, exactly as written. Run `$V ui press "Previous page"`, then `$V ui wait "Page 1 of 2"`.
- **Explanations.** Run `$V ui wait "(by mouth, twice a day)"`. The original `PO BID` stands before it.
- **Select.** Run `$V ui press "0.125 mg"`, then `$V capture read-page/selected`. The value is `1` in the text, and the picture has a box around the same dose on the original page.
- **Remove the mark.** Run `$V ui key escape`, then `$V capture read-page/not-selected`. No value is `1`, and the box is gone.
- **More notes.** Run `$V ui press "More about this page"`, then `$V ui wait "Select a marked value to see where it is"`.
- **Unread pages.** Run `$V ui press "Open another PDF"`, `$V choose "Yes, close it" mixed-pages.pdf`, then `$V ui wait "Pages that the app could not read or check: 2–3."`. Run `$V capture read-page/unread-areas`. The picture has a dashed outline around each area that the app could not read.
- **Next page.** Run `$V ui press "Next page"`, `$V ui wait "Page 2 of 4"`, then `$V ui wait "The app found no text it can read on this page."`. Run `$V capture read-page/unread-page`.
- **Previous page.** Run `$V ui press "Previous page"`, then `$V ui wait "Page 1 of 4"`.
- **Date order.** Run `$V ui press "Open another PDF"`, `$V choose "Yes, close it" lab-report.pdf`, then `$V ui wait "(it is not clear which number is the month)"`.

## Gotchas

- One control can hold an amount and its unit, such as `<0.01 ng/mL`. `press` needs the whole name.
- The same value can appear several times. Give `press` a number, such as `$V ui press "PO BID" 2`.
- The mark and the dashed outlines are only in the picture.
- [The baseline](../../../../docs/development-baseline.md) lists what the reader gets wrong in the development documents. Check there before you report a new bug.
