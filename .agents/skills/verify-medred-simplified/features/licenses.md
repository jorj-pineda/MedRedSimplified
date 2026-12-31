# Licenses

The empty window has a list of the licenses of everything in the app. A reader opens and closes it.

## Sub-features

- `licenses-open`: shows the licenses.
- `licenses-close`: hides them.

## How to get to it (user POV)

- Press `Licenses` in the empty window.

## Driving it with verify.sh

Preconditions: no document is open.

- **Open.** Run `$V ui press "Licenses"`, `$V ui wait "MedRed Simplified and the software that it contains"`, then `$V capture licenses/open`. The text matches `src-tauri/licenses.txt`.
- **Close.** Run `$V ui press "Licenses"`, `$V ui gone "MedRed Simplified and the software that it contains"`, then `$V capture licenses/closed`.

## Gotchas

- The list is not there while a document is open.
