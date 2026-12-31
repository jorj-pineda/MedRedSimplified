# Close a document

The app saves nothing, so it asks before it closes or replaces an open document. The reader can keep the document or close it. The window closes without a question when no document is open.

## Sub-features

- `close-ask`: asks, and says that the session will be lost.
- `close-keep`: keeps the document after `No, keep it open` or Escape.
- `close-confirm`: removes the document and ends its PDF reader.
- `close-window`: asks before the window closes, then ends the app.
- `close-empty`: closes the window at once when no document is open.

## How to get to it (user POV)

- Press `Close document`.
- Press `Open another PDF` while a document is open. [Open a document](open-document.md) covers this one.
- Press the red button of the window.
- Choose `Quit MedRed Simplified` in the menu, or press Cmd+Q.

## Driving it with verify.sh

Preconditions: no document is open.

- **Open.** Run `$V choose "Choose a PDF" lab-report.pdf`, then `$V ui wait "Troponin I"`.
- **Ask.** Run `$V ui press "Close document"`, `$V ui wait "you will lose this session"`, then `$V capture close-document/question`.
- **Keep with the button.** Run `$V ui press "No, keep it open"`, `$V ui gone "Close this document?"`, then `$V ui wait "Troponin I"`.
- **Keep with Escape.** Run `$V ui press "Close document"`, `$V ui wait "Close this document?"`, `$V ui key escape`, `$V ui gone "Close this document?"`, then `$V ui wait "Troponin I"`.
- **Close.** Run `$V ui press "Close document"`, `$V ui press "Yes, close it"`, `$V ui wait "Choose a PDF"`, then `$V capture close-document/closed`. No PDF reader runs.
- **Quit asks.** Run `$V choose "Choose a PDF" lab-report.pdf`, `$V ui wait "Troponin I"`, `$V ui menu "Quit MedRed Simplified"`, `$V ui wait "Close this document?"`, then `$V ui press "No, keep it open"`. The app still runs.
- **Close the window.** Run `$V ui gone "Close this document?"`, `$V ui press "AXCloseButton"`, `$V ui wait "Close this document?"`, `$V ui press "Yes, close it"`, then `$V ended close-document/ended`.
- **Quit without a document.** Run `$V cleanup`, `$V launch`, `$V ui key cmd,q`, then `$V ended close-document/ended-empty`. Nothing asks.

## Gotchas

- After `ended`, there is no window left to drive. Run `cleanup` before the next feature.
- While the question is open, the rest of the window is not in the tree.
