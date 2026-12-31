# Open a document

A reader opens one PDF from the computer. The app shows the original page beside the text that it read. If a file does not open, the app says why, and a document that was open stays open.

## Sub-features

- `open-picker`: opens a PDF with the file picker.
- `open-cancel`: goes back when the reader cancels the picker.
- `open-another`: replaces the open document, after a question.
- `open-refused`: explains why a file did not open.
- `open-drop`: opens a PDF that the reader drops on the window.
- `open-stop`: stops a PDF that takes long to open.

## How to get to it (user POV)

- Press `Choose a PDF` in the empty window.
- Press `Open another PDF` while a document is open.
- Drop a PDF on the window.

## Driving it with verify.sh

Preconditions: no document is open.

- **Before.** Run `$V capture open-document/before`. The window has `Choose a PDF`, and no PDF reader runs.
- **Cancel.** Run `$V ui press "Choose a PDF"`, `$V ui press "Cancel"`, then `$V ui wait "Choose a PDF"`. The window is empty again.
- **Open.** Run `$V choose "Choose a PDF" lab-report.pdf`, then `$V ui wait "Troponin I"`. The name of the file is a heading.
- **Proof.** Run `$V capture open-document/opened`. The values match `tests/fixtures/lab-report.txt`, the picture shows the original page beside the text, and one PDF reader runs.
- **Refused file.** Run `$V ui press "Open another PDF"`, `$V choose "Yes, close it" locked.pdf`, then `$V ui wait "This PDF is locked with a password."`. Run `$V ui wait "This document is still open."` and `$V ui wait "Troponin I"`. The lab report is still there. Run `$V capture open-document/refused`.
- **Another document.** Run `$V ui press "Open another PDF"`, `$V choose "Yes, close it" discharge-summary.pdf`, `$V ui wait "Example Valley Hospital"`, then `$V ui gone "Troponin I"`. Run `$V capture open-document/replaced`. One PDF reader runs, not two.

## Gotchas

- `open-drop` has no command, because a drag needs the mouse of the person at the Mac. Report it as not driven.
- `open-stop` has no command, because the invented documents open too fast. Report it as not driven.
- The question before `Open another PDF` comes before the picker, so `Yes, close it` is the button that opens the picker.
- The picker shows the folders of the person at the Mac on its left side. `ui tree` leaves them out, but a picture does not. Do not capture while the picker is open.
