# MedRed Simplified roadmap

## What v0.1 should do

Open an English discharge summary or lab report with a reliable PDF text layer. Let the reader compare each explanation with the original page, see what the app could not verify, and close the document without saving it.

The first public release is an **on-screen reader** for Apple Silicon Macs and Windows PCs. It is only in English. It shows the original page, marks the values, and explains them. It has no language model. Translation and plain English stay in the project, turned off in public builds.

Jorge chose this on 2026-12-28. In the six development documents, the app could translate only 38 of 253 lines safely, and two attempts to raise that failed. See [the translation results](docs/translation.md).

On the same day, he also moved Spanish out of v0.1, because no qualified medical Spanish reviewer is available for a while. Without Spanish explanations, a Spanish interface would show `BID` without a word about it, which the [safety rules](AGENTS.md#safety-rules-for-health-content) forbid. So public builds leave out both. The Cargo feature `spanish` turns them on for development. An AI review of the Spanish does not replace that person.

He also moved highlighted instructions, such as "Do not drive", out of v0.1. The app would miss some, and a person could think that an instruction without a highlight does not matter. The original page still shows every instruction.

**The next milestone is a working basic reader.** Open both [synthetic PDFs](tests/fixtures/README.md) in basic mode. Select a value, find it on the original page, and confirm that its text and context stay intact. Repeat with a damaged text layer and confirm that the app withholds unreliable results.

| Work | When it can ship |
|---|---|
| Text PDFs, basic mode, accessible comparison, privacy | Required in every build released to the public |
| Spanish interface and explanations | After v0.1. A person with medical experience must review them first. |
| Full mode | After v0.1. Each language must pass its own evaluation before a public build includes it. |
| Scanned PDF pages and rules-based checklists | Optional. Disable each path that lacks evidence, including combinations. Their absence need not delay the reader. |
| Photos, saving, print, copy and export | After v0.1. Closing the reader discards the session. |

Check a box only when the work lands on the default branch. Link the evidence for release decisions in the [evaluation record](docs/evaluation.md). Follow [AGENTS.md](AGENTS.md) for safety rules and build commands.

## What works today

- [x] Apache-2.0 project, Rust, Tauri and React, bilingual interface and disclaimer.
- [x] macOS and Windows CI checks builds, tests, licenses and networking dependencies. Windows automation checks the window title.
- [x] Pick or drop a PDF, limit it to 100 MB and 200 pages, and render each page beside its extracted text.
- [x] Read text and positions with PDFium. Warn about hidden characters, missing text and unreadable files. Compare both synthetic PDFs with expected text and values in [extraction tests](src-tauri/crates/extraction/tests/pdf.rs).
- [x] Refuse a PDF when packed text inside it fails its checksum, or when zeros fill a part of it, because PDFium would leave out the text and not say so. The app cannot find all damage. For example, it does not check a protected PDF, other damage in the parts that are not packed, or data with an unusual description. Damaged pictures are not reported.
- [x] Read and draw each PDF in its own process, without access to the user's files or the network. Refuse the PDF if the sandbox does not work. Nobody has tested this on Windows 11 yet. See the [worker results](src-tauri/crates/worker/README.md).
- [x] Mark values, dates, frequencies and known medicines in the text. Explain them in English, or say that they are not clear. A build with the Cargo feature `spanish` also explains them in Spanish. Select one to see its place on the page.
- [x] Ask before an open document closes or is replaced, and before the window closes. Keep the old document when a new file does not open. The app does not ask when the reader logs out, shuts down, or chooses "Quit" in the macOS Dock menu.
- [x] Standalone libraries lock values, reword risky phrases, validate placeholders, numbers and negations, retry Spanish translation once, find checklist items in original text, and read one page image with PP-OCRv5. The reader does not use the checklist or the OCR.
- [x] Show Spanish below the English lines of each part of a page, with a model file that the reader chooses. The original stays when a sentence has no clear end, when a check fails, when the line that introduces it stays in English, or when a line about a medicine does not start with its own status, such as NEW, CONTINUE or STOP. Without a model, the reader works as before. Only a build with the Cargo feature `translation` has this: no language has passed the [evaluation](docs/evaluation.md) for full mode.
- [x] Compare [Spanish models](docs/translation.md), [OCR engines](docs/ocr.md) and [sandbox options](docs/network-blocking.md). These experiments cover individual components. Gemma 4 E4B replaced Qwen3.5 4B after a blind test. In [the latest one](docs/translation.md#third-test), 2 of 89 accepted translations were wrong and none was harmful.

## Phase 1: Prepare evaluation and test feasibility

Start these tasks alongside Phase 2. The first change should add synthetic PDFs and expected outcomes for a column-drawn lab table, a raised fraction and a filled form field. Record how the current reader handles each one before changing extraction. Use invented documents throughout. Resolve feasibility before committing to a model or publishing requirements.

- [ ] Recruit a second reviewer with medical Spanish experience. Seek advice on medical device rules for patient-facing software. Start Windows signing and model hosting decisions.
- [ ] Follow the [evaluation protocol](docs/evaluation.md). Prepare development cases, regression cases and a sealed set of whole documents. Run the current reader on development cases to establish a baseline.
- [ ] Test the worker with PDFium and real local inference on both platforms. Include GPU initialization, CPU fallback, cancellation and worker shutdown. On a Mac, all of these work with the real model. Left: Windows. End the OCR process before the language model loads, because macOS keeps about 440 MB for a process after OCR. Test OCR there before enabling scans.
- [ ] Measure basic mode at 4 GB and full mode at 8 GB with GPU disabled. The 5.2 GB model may not fit. Use constrained runs early and actual target hardware before publishing requirements. Only basic mode is needed for v0.1. Record peak memory, time to first result, total time and memory after close. If a target fails, optimize or obtain Jorge's approval for a revised target. In one run on a Mac with 16 GB, the peaks of all processes of the packaged app [added up to 640 MB](src-tauri/crates/worker/README.md#memory-of-the-whole-app) for 200 full pages. Left: Windows, and a computer with 4 GB.
- [ ] Check dependency and model licenses, distribution terms, host file limits and deployment restrictions before selecting binaries.

## Phase 2: Make text PDFs trustworthy

Work in [extraction](src-tauri/crates/extraction), the [document backend](src-tauri/src/document.rs) and [page view](src/views/PageView.tsx). Use the Phase 1 development cases.

- [ ] Identify PDFs by content. Test malformed files, mixed scanned and digital pages, and limits. Mark every unread page in the reader and in the document summary. The summary also lists pages with words that the app could not read. The app refuses a damaged file that names fewer pages than it has.
- [ ] Reconstruct reading order from positions. Keep raised fractions intact and each lab result with its test, unit, range and printed flag. If a PDF stores a table of results or medicines column by column, the reader puts an outline around most such tables on the page image. Left: tables without known headings or numbers, words in rows that stand close together, long names beside long instructions, and putting the rows together.
- [ ] Compare the text layer with the rendered page. Handle hidden, covered, off-page, low-contrast and faulty embedded OCR text. Read filled fields or flag missing content.
- [ ] Preserve headings, lists, negations and sentences across line and page breaks. Keep source locations for each segment. A warning heading such as "Do not take:" can cover several items. If the PDF stores it apart from its list, or beside another heading on the same line, the reader puts an outline around the place on the page image. Left: a table whose columns stand too close together to tell apart, and a list that goes on at the top of the next page.
- [ ] Withhold derived results for unreliable regions. If the boundaries are unclear, show the original page alone with a localized warning. Never silently skip a page.

## Phase 3: Deliver basic mode and isolate processing

Build the reader on Phase 2. Start the worker from the Phase 1 prototype in parallel. Both must pass before public use.

- [x] Connect [locking](src-tauri/crates/locking) to the reader. The reader marks dates and values, and shows their place on the page. The reader does not highlight an unknown medicine name as a medicine. It can mark a number in the name, or call the name not clear. In the five invented lines of a test, the doses, dates and frequencies beside 27 such names stay the same. A name that ends in a number can still run into a dose, as in "Zemqarivox 3 1/2 tablet". The text stays as written, but the reader highlights `3 1/2` as one number.
- [ ] Build and review the bilingual glossary. Explain frequencies beside the exact original even in fallback text. Rates such as `5 mL/hr` have no Spanish explanation yet. The reader marks them as not clear. It already says that sentences stay in English. Left: explain rates, and finish the reviews.
- [ ] Keep the disclaimer on every results screen. The warning before close or replacement works, with the exceptions above. With an invented page, Tab reaches every control, and paging with the keyboard skips no text, at 100%, 200% and 300% in the Mac's web engine and in Chromium, which Windows uses. A development build looked right on a Mac in Spanish, also at 200%. Left: test screen readers and cancellation, use the keyboard in both desktop apps, and inspect the Windows app visually.
- [ ] Move PDF parsing, OCR and inference behind a Rust worker interface. PDF parsing and inference have their own processes. Left: OCR. Pass data through pipes. Apply the [worker rules](docs/network-blocking.md#rules-for-the-worker) before sending document bytes. Fail closed if isolation fails.
- [ ] Test macOS deny-by-default isolation and Windows 11 AppContainer without capabilities. Automate every route with controls, including browser handoff. Audit dependencies and keep model delivery separate.
- [ ] Complete the next milestone above on both platforms with no model installed and the network disabled.

## Phase 4: Add local rewriting

**Not in v0.1.** Only a build with the Cargo feature `translation` has it.

Use the trusted segments and isolated worker. Keep basic mode available when memory is insufficient, a model is missing or a model fails verification.

- [ ] Support model file import first. The app accepts only the tested file, checks its size and checksum before each load, and remembers its path. Left: add a user-started 5.2 GB download with progress and cancellation. Verify the size and checksum there too.
- [ ] Evaluate plain English separately from Spanish. Compare models by meaning, coverage, readability and speed. A replacement model must pass the same checks. Never switch to an unevaluated backup.
- [ ] Accept only verified rewrites in the interface. Test missing, repeated and reordered values, invented numbers, lost negations, altered drug names, wrong-language replies, task commentary and instructions embedded in PDFs.
- [ ] Show each result beside its source as it becomes ready. Explain fallback in the chosen language. Both work for Spanish. The app keeps finished parts while the document is open, so a page that the reader opens again is there at once. Left: make untranslated warnings prominent.
- [ ] Translate more of the text that stays in English. A line with a medicine, a dose or how often to take it stays, unless it starts with its own status: the layout cannot always show that a medicine is current. A list stays whole when its first line has a word such as "not" or "if", or when that line is not in Spanish. It ends at a heading with a common name, such as "Activity", in larger text than the body and not smaller than the line that starts the list. "Medications", "Hospital stay" or "Reason" do not end a list that starts with such a word. So a document whose headings have the size of the text can stay in English from that line on. The app does not know which text is bold, and that could help. Table rows, label rows, check boxes, turned text and lines that the PDF stores out of order also stay.
- [ ] Find the first line of a list in more layouts. The app can miss one that looks like another item, such as "• Tablets on pause" above "• Ibuprofen", or a full sentence without a word such as "these" above lines without bullets.
- [ ] Test cancellation during loading and inference on Windows. On a Mac, a translation stops at the next word. Without a GPU, a normal line stops in less than a second there, and [very long text](docs/translation.md#stopping-without-a-gpu) in about 6 seconds. The app reads the fixed prompt once and [reuses it](docs/translation.md), without carrying text between segments.

## Phase 5: Qualify optional features

Develop these independently. Leave unqualified controls and processing paths disabled. Run Phase 6 on each combination offered to readers.

### Scanned PDF pages

- [x] Read one page image with PP-OCRv5 in the [`ocr` crate](docs/ocr.md), with a telemetry-free runtime. CI checks on both platforms that the library cannot upload data.
- [ ] Connect the crate to the reader. Ship the models with their licenses, and add the app to the upload check. Turn off ONNX Runtime telemetry at the start of `main`.
- [ ] Handle text in two columns first, because the crate joins lines across them. It marks most of these lines now. Left: the app must use the mark, and the order of the lines. Then handle sideways, upside down and rotated pages.
- [ ] Choose the text layer or OCR per page. Flag handwriting, uncertain characters, strange decimals, fractions and letters in numbers. Confidence alone cannot establish accuracy.
- [ ] Show the source crop for every OCR value and the whole lab row for each result. Test real scans of invented pages with unfamiliar fonts and mixed PDFs. Apply the [scan criteria](docs/evaluation.md#optional-features).

### Rules-based checklist

- [ ] Keep the checklist hidden until it passes on fresh summaries. The [earlier independent test](src-tauri/crates/checklist/tests/summaries.rs) found 133 of 176 correct and four dangerous results. Fixes to those examples need independent retesting.
- [ ] Group medicines, stops, appointments, restrictions, precautions and warnings. Preserve urgency, show uncertainty, link every item to the original, and distinguish no items from unread pages.
- [ ] Apply the [checklist criteria](docs/evaluation.md#optional-features). Keep scanned content out of checklists until the combined workflow passes.

## Phase 6: Evaluation on synthetic data

Freeze the candidate after the required paths and any included options are integrated. Use the [sealed evaluation procedure](docs/evaluation.md) only now.

- [ ] Record human review, per-language results, omissions and fallback rates for the complete reader. Resolve every failed requirement or exclude the affected option and retest.
- [ ] Run the packaged app offline and capture traffic during processing with networking available. Verify no document-related traffic or telemetry. Inspect logs, crash reports, temporary files and backups after close, replacement, cancellation and crashes. Clear memory where possible and document limits. [Two checks on a Mac](docs/privacy-checks.md), the second with the English reader, found none of the document text that they searched for. Neither used the release. Repeat them with the candidate, and on Windows.
- [ ] Repeat hardware tests on both platforms with all shipping components. Publish supported configurations and exclusions. Write SECURITY.md with the threat model, evidence, platform differences and private reporting instructions.

## Phase 7: Publish v0.1

- [ ] Close the regulatory review and record Jorge's release decision against the evidence. Confirm unsupported paths are disabled.
- [ ] Release like [YumuZip](https://github.com/jorj-pineda/YumuZip): a version tag builds a DMG for Apple Silicon and a zip for Windows, with checksums, into a draft that Jorge publishes. v0.1 can ship without paid certificates. Then the notes must say how to open the app the first time. Sign and notarize when the accounts exist.
- [ ] The app ships with the licenses of PDFium and everything else that it contains. The first screen shows them. Left: the licenses of ONNX Runtime and the OCR models when the app uses them. Test clean installation, offline use and removal on both systems.
- [ ] Update the README with actual requirements, limitations, synthetic screenshots and usage. Add CONTRIBUTING.md. Verify the release workflow publishes only tested installers, then publish v0.1.0.

## After v0.1

- Highlight instructions, such as "Do not drive". First measure how many the app misses in development documents, and decide how to say that a highlight can be missing.
- Explain lab reports in plain words, in English and Spanish. Say what each test measures, and repeat the range and the flag that the report prints. Take each explanation from a list that a person with medical experience has reviewed, and never let the model write it. Do not say whether a result is good or bad, or what may have caused it. That needs a change to the [safety rules](AGENTS.md#safety-rules-for-health-content) and a new look at medical device rules.
- Open several PDFs at the same time and switch between them. v0.1 opens one at a time. Keep the pages, values and translations of each document apart, and ask before closing any of them. Measure memory with several open.
- Revisit print and copy first for readers who need results away from the computer. Include the disclaimer and warn about unencrypted output. Add PDF export after reviewing privacy risks.
- Add optional encrypted SQLite storage with an OS keychain key, deletion, notes and checklist state. Keep saving off by default.
- Evaluate PNG, JPEG, HEIC licensing, photos above 25 megapixels, camera capture, lighting and perspective. Test unreadable images and handwriting.
- Reconsider model suggestions only with independently verified links to original instructions. Keep rules as the source of checklist items.
- Explore Linux packages and Tauri on iOS and Android, including touch layouts, mobile performance and store distribution.
