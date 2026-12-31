---
name: verify-medred-simplified
description: Launches the real MedRed Simplified desktop app on a Mac, drives it as a reader would, and captures evidence. Use it to prove a change to the window, the PDF reader, the marked values, the questions before closing, or the text size, or to reproduce a bug in the app.
---

# Verify MedRed Simplified

One script builds a separate copy of the public English app, starts it, and drives it through macOS accessibility. It presses controls by the name that a screen reader would say. It does not move the mouse, and most of it works while the window is behind others. The person at the Mac sees a window appear.

Run everything from the repository root:

```bash
V=.agents/skills/verify-medred-simplified/scripts/verify.sh
$V build      # After each change to the source. Allow several minutes for the first build.
$V launch     # Returns when the button "Choose a PDF" is there
$V doctor     # Run it first, and again when anything looks wrong
# Drive one or more features from features/README.md, and capture each state
$V cleanup    # Always, also after a failure
```

## Rules

- Open only the invented documents that `launch` copies from `tests/fixtures/` and `tests/development/`. Never open a real medical paper, not even to reproduce a bug.
- Never drive an app that `launch` did not start. The script refuses to.
- Only one verification can run on a Mac at a time, because all copies share one data folder. If `launch` finds another one, wait for it. Do not end it.
- Do not commit evidence, and do not attach evidence to a pull request unless every document in it is invented.

## Launch

`build` needs an Apple Silicon Mac and the tools in [AGENTS.md](../../../AGENTS.md#building-and-testing). It makes a release build with its own identifier, `io.github.jorj-pineda.medred-simplified.verify`. So the settings of an installed or development app stay as they are. It moves the app to `.audit/verify/build/`, which Git ignores.

`launch` starts with no saved settings. It fails after 15 seconds if the window is not usable. The output of the app is in `.audit/verify/run/app.log`.

The program that runs the shell needs two permissions in System Settings, under Privacy & Security: Accessibility, and Screen & System Audio Recording. Only the person at the Mac can give them. The screen must be unlocked.

## Doctor

`doctor` changes nothing. It checks that the process is the one from `launch`, that the source has not changed since `build`, that the app offers only English, that the disclaimer is there, and that both permissions work.

## Drive

| Command | What it does |
|---|---|
| `$V choose "<button>" <file>` | Presses a button that opens the file picker, and opens an invented document |
| `$V ui press "<name>" [number]` | Presses a control with exactly this name. The number picks one of several, counted from 1. |
| `$V ui wait "<text>"` | Waits up to 15 seconds for a text, and fails without it |
| `$V ui gone "<text>"` | Waits up to 15 seconds until a text is gone |
| `$V ui key <key>` | Sends `escape`, `cmd,+`, `cmd,-`, `cmd,0` or `cmd,q` to the app only |
| `$V ui menu "<item>"` | Chooses an item of the menu bar |
| `$V ui tree` | Prints everything in the window. Use it to find names. |

A marked value is an `AXCheckBox` in the tree. Its value is `1` while it is selected. The red close button is `AXCloseButton`.

## Evidence

`$V capture <feature>/<state>` writes three files to `.audit/verify/evidence/`:

- `.txt`: the window as text, also the part that is scrolled out of view
- `.png`: the window as a picture
- `.process.txt`: the commit, the hash of the source, the processes that read PDFs, and the open network connections

`$V ended <feature>/<state>` records that the app and its PDF readers ended on their own.

A proof needs all of these:

- The state before and after the action, reached through the controls above. Unit tests and direct calls to the backend do not count.
- A look at the picture. The text does not show marks, outlines or overlaps.
- For health content, the clinical values in the `.txt` file, compared with the expected text beside the fixture. The app must show them exactly as written.
- For an open document, one PDF reader process. After it closes, none.
- No network connections. The list is one moment, so it does not prove that there was never one.
- A report of every entry point that you did not drive.

## Cleanup

`cleanup` ends only the process that `launch` started, checks that its PDF readers ended, and removes the data of this copy and `.audit/verify/run/`. It keeps `.audit/verify/evidence/`, and the build for the next run. Confirm that the evidence is still there.

## What this does not cover

- Windows. This script runs only on a Mac.
- The downloads. A release needs its own test, because `build` changes the identifier.
- Builds with Spanish or the language model.
