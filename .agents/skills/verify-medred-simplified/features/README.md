# MedRed Simplified verification map

This folder lists what a reader can do in the app, and how to prove each part. Read this page first, then follow the file of the feature.

## Before each feature

- Run `build`, `launch` and `doctor` from [SKILL.md](../SKILL.md). `V` is the path of `verify.sh`.
- Each file starts in the state after `launch`, with no document open. To go back there, run `cleanup` and `launch`.
- Only the documents of `tests/fixtures/` and `tests/development/` are there. Their folders describe them.

## Proof

- Capture the states that the file names, and look at each picture.
- Report each way to reach the feature that you did not drive. Do not count it as verified through another way.
- If a step fails, report it. Do not change the step to make it pass, unless the feature changed on purpose.

## Shape of each file

A title and one paragraph, then `Sub-features`, `How to get to it (user POV)`, `Driving it with verify.sh`, and `Gotchas`.

## Features

- [Open a document](open-document.md): the file picker, a second document, and a file that the app refuses
- [Read a page](read-page.md): the values and explanations, their place on the page, other pages, and unread pages
- [Close a document](close-document.md): the question, both answers, and every way to close the window
- [Text size](text-size.md): the buttons and the shortcuts
- [Licenses](licenses.md): the licenses of everything in the app
