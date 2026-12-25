# MedRed Simplified roadmap

This plan covers the work from an empty repository to a desktop release, followed by Linux and mobile support. Check off each milestone when it lands. [AGENTS.md](AGENTS.md) holds the design and safety rules that every phase must follow.

## Phase 0: Project setup

> Goal: a buildable skeleton with CI, documentation, and synthetic test data.

- [x] Create the repository and add initial documentation
- [x] Choose an open-source license (Apache-2.0)
- [x] Add the Apache-2.0 `LICENSE` file
- [x] Scaffold a Tauri v2 project with a Rust backend and a React frontend
- [x] Set up `rustfmt`, `clippy`, Prettier, and ESLint
- [x] Set up English and Spanish interface strings
- [x] Add a `.gitignore` for Rust, Node, Tauri build output, and model weights
- [x] Add GitHub Actions checks on macOS and Windows: `cargo check`, `cargo clippy`, `cargo test`, and the frontend type-check
- [x] Add a CI check for dependency licenses and unexpected networking libraries
- [x] Create `tests/fixtures/` with at least two synthetic documents and their expected text and values:
  - A discharge summary with medications, follow-up dates, and activity restrictions
  - A lab report with invented values
- [x] Confirm that the app opens a window on macOS and Windows
  - On Windows, CI checks the window title. Nobody has checked how the window looks there yet.
- [x] Prototype network blocking for a worker process on macOS and Windows, and [record what each platform can enforce](docs/network-blocking.md)

## Phase 1: File import and text extraction

> Goal: the user can drop in an English PDF or photo and see the extracted text beside the page image.

- [x] Add drag-and-drop and a file picker for PDF files
- [ ] Accept PNG, JPEG, and HEIC files
  - Check HEIC decoder licensing before choosing a library
- [x] Limit file size to 100 MB and PDFs to 200 pages
- [ ] Detect file types by content
- [x] Extract text and positions from PDF text layers
- [ ] Rebuild the reading order from positions
  - PDFium returns text in drawing order, so a table that is drawn by column loses its rows
  - A raised fraction can move to its own line, which separates `1 1/2` into `1` and `1/2`
- [ ] Decide how to treat hidden text, which can differ from what the page shows
  - For now, the app leaves it out and says so
  - The app does not detect text that is covered, off the page, or the same color as the page
- [ ] Read filled form fields, which the page image shows but the extracted text leaves out
- [x] Compare PP-OCRv5 and Tesseract on synthetic scans and phone photos, and [record the results](docs/ocr.md)
  - PP-OCRv5 was chosen. Windows outside CI, real scans, real photos, and Apple Vision are not tested yet.
- [x] Read one page image with PP-OCRv5 in the `ocr` crate, on macOS and Windows
  - It uses an ONNX Runtime build without telemetry, and CI checks that the library cannot upload data
  - It marks low confidence, letters in place of digits, unusual numbers, and `H` or `L` flags
- [ ] Connect the `ocr` crate to the app
  - Put the models and their license files in the app
  - Add the app to the upload check in CI
  - Handle text in two columns first, because the crate joins lines across them
  - Turn off ONNX Runtime telemetry at the start of `main`, before other threads start
  - Show the image of the whole lab row, because the engine can miss an `H` or `L` flag
  - Convert positions on PDF pages that the file rotates
  - Shrink photos above 25 megapixels
- [ ] Read pages that are sideways or upside down
- [ ] Choose the text layer or OCR for each page, and detect bad text layers
- [ ] Keep each lab value with its test name, unit, and reference range
- [ ] Mark low-confidence text, and flag handwriting where the app can detect it
- [x] Show clear errors for PDFs that the app cannot open, and a note for pages without text
- [ ] Show clear errors for unreadable images
- [ ] Test extraction against the synthetic fixtures

## Phase 2: Basic mode

> Goal: the app is useful without a language model, in English and Spanish.

- [x] Detect and lock doses, frequencies, dates, numbers, units, lab values, and common drug names
  - The drug list has about 230 names. The model can still change a name that is not on it.
- [x] Reword risky phrases by code, such as "hold" when it means "do not take"
- [ ] Build an English and Spanish glossary of medical terms and abbreviations
- [ ] Highlight locked values, dates, and instructions, with the image crop beside values from OCR
- [ ] Label the order of numeric dates, or flag them as ambiguous
- [x] Build a rules-based checklist from the original text:
  - Medication instructions
  - Follow-up appointments
  - Activity restrictions and precautions
  - Warning signs, such as "call your doctor if"
  - The app does not show it yet
  - The rules are not good enough to show on a screen. In the first run of an independent test on ten new summaries, 133 of 176 items were right (76%), 19 were unclear or unsorted, 20 were wrong, and 4 were dangerous. The 4 reported examples are fixed, but close variants can still fail, and no new text has measured the result. Do not show the checklist until new summaries give at least 90% and no dangerous result.
- [ ] Group checklist items by category, and link each one to its source
- [ ] Show a "no items found" state
- [ ] Show the disclaimer on every results screen in the chosen language
- [ ] Test that values match the source exactly in both languages
- [ ] Run basic mode with memory limited to 4 GB

## Phase 3: Plain-language rewriting

> Goal: full mode rewrites English documents in plain English or Spanish with a local model.

- [ ] Compare three or four models through `llama.cpp`
  - [Four models were tested in Spanish](docs/translation.md). Qwen3.5 4B was chosen first, and Gemma 4 E4B replaced it after a blind test. Plain English is not tested yet.
  - Test plain English and Spanish output separately
  - Rank by meaning errors first, then fallback rate, readability, and speed
  - Require a license that is compatible with the project
- [ ] Add a model download (5.2 GB) that the user starts, with progress and checksum verification
- [ ] Add "Import model from file" with the same verification
- [ ] Offer basic mode when the model is missing or the device has too little memory
- [x] Translate one segment at a time into Spanish with locked values as placeholders
- [ ] Do the same for plain English
- [x] Validate placeholders, new numbers, and negations in both languages
- [x] Retry a failed segment once, then keep the original
- [ ] Show a note beside a segment that stays in the original
- [ ] Read the model's instructions once per document. They take a third of the time now.
- [ ] Show each verified segment as soon as it is ready
- [ ] Use the model to suggest checklist items that the rules miss, with a required link to the original text
- [ ] Treat document text as untrusted model input, and test documents that contain hidden instructions
- [ ] Test dropped, repeated, and reordered values, lost negations, and invented numbers
- [ ] Run full mode with the GPU disabled and memory limited to 8 GB
  - The 5.2 GB model may not fit. Nobody has tested a real 8 GB computer.

## Phase 4: Reading view, saving, and export

> Goal: the user can compare, save, and print results.

- [ ] Show the original and the rewrite side by side, aligned by segment
- [ ] Highlight the source when the user selects a rewritten sentence
- [ ] Add "Save on this device", with encrypted SQLite and the key in the OS keychain
- [ ] Discard unsaved documents on close, after a warning
- [ ] Let the user delete saved documents
- [ ] Let the user check off items and add notes
- [ ] Export the rewrite and checklist as a PDF, print them, or copy them
  - Include the disclaimer in every export
  - Tell the user that exported files are not encrypted
- [ ] Support screen readers, keyboard navigation, and larger text

## Phase 5: Privacy and security hardening

> Goal: show that documents stay on the device.

- [ ] Move PDF parsing, OCR, and inference to a worker process with no network access
  - End the OCR process before the language model loads, because macOS keeps about 440 MB for a process after OCR
- [ ] Sandbox the worker as described in [the network blocking results](docs/network-blocking.md), and keep every tested route as an automated test
- [ ] Repeat the network blocking experiment on Windows 11, and test GPU use inside an AppContainer
- [ ] Audit dependencies for network calls
- [ ] Run the full pipeline with the network disabled
- [ ] Capture network traffic during document processing and confirm that there is none
- [ ] Check logs, crash reports, temporary files, and backups for document content
- [ ] Clear document data from memory on close where possible, and document the limits
- [ ] Write `SECURITY.md` with the threat model, platform differences, and reporting steps

## Phase 6: Evaluation on synthetic data

> Goal: meet the quality bar before release.

- [ ] Expand the test set to 10 to 20 synthetic documents from varied settings
- [ ] Measure both output languages against these criteria:
  - **Value preservation.** Every displayed value matches the source document. The release bar is 100%.
  - **OCR value accuracy.** Count wrong values that the app did not flag.
  - **Meaning.** Rewrites do not reverse, drop, or add an instruction. The release bar for Spanish, on new text, is no harmful translation and at most 1 in 50 wrong. In [the last test](docs/translation.md#second-test), 2 of 84 were harmful and 3 were wrong.
  - **Completeness.** The proposed release bar is at least 90% of actionable items in the checklist.
  - **Readability.** English text is at or below an 8th-grade level. Spanish text uses a Spanish readability formula, because Flesch-Kincaid is designed for English.
  - **Fallback rate.** Count segments that show the original because validation failed.
- [ ] Have Jorge review the Spanish glossary, warnings, disclaimer, and sample rewrites
- [ ] Seek a second review of Spanish dosing phrases and warnings from someone with medical experience
- [ ] Record the results in `docs/evaluation.md`

## Phase 7: Desktop release

> Goal: users can install v0.1 on macOS and Windows.

- [ ] Get advice on medical device rules for patient-facing software before the public release
- [ ] Sign and notarize the macOS app through the Apple Developer Program
- [ ] Choose how to sign the Windows app
- [ ] Build a `.dmg` for Apple Silicon Macs
- [ ] Build an `.msi` or `.exe` installer for Windows
- [ ] Include the license files of PDFium, ONNX Runtime, and the OCR models in the installers
- [ ] Publish installers from a GitHub Actions release workflow
- [ ] Choose where to host the model file, and check the host's file size limit
- [ ] Complete the README with installation steps, screenshots, and a usage guide
- [ ] Add `CONTRIBUTING.md`
- [ ] Publish v0.1.0

## Phase 8: Linux and mobile

> Goal: support more devices after the desktop release.

- [ ] Add a Linux build and packages
- [ ] Evaluate Tauri v2 on iOS and Android
- [ ] Add camera capture
- [ ] Adapt the interface for small screens and touch
- [ ] Measure model size and speed on phones
- [ ] Test OCR on photos with varied lighting and angles
- [ ] Distribute through the App Store and Play Store

## Decisions made

| Decision | Choice | Reason |
|---|---|---|
| License | Apache-2.0 | Permissive, with an explicit patent grant |
| App stack | Rust and Tauri v2 | One small desktop app for both platforms, with strict types for safety checks |
| Frontend | React | Matches AutoSubs |
| v0.1 platforms | macOS on Apple Silicon and Windows, without Intel Macs | Jorge can test on both |
| Languages | English source, with English and Spanish output and interface | Serves Spanish-speaking patients who receive English documents |
| Spanish source documents | Not in v0.1 | They need their own value detection, OCR tests, and fixtures |
| Spanish reviewer | Jorge | Jorge knows Spanish. A second reviewer with medical experience is preferred. |
| App store fees | Jorge will pay for the Apple and Google Play developer accounts | Apple is needed for the macOS release, and Google Play for Android in Phase 8 |
| Memory | Full mode at 8 GB, basic mode at 4 GB | A 4B model does not realistically fit on a 4 GB device |
| Model delivery | User-started download or file import | Keeps the installer small and supports offline setup |
| Inference engine | `llama.cpp` | Wide model support |
| Language model | Gemma 4 E4B, with Qwen3.5 4B as the backup | [Translation results](docs/translation.md) |
| OCR engine | PP-OCRv5, with Tesseract as the backup | [OCR results](docs/ocr.md) |
| Storage | Encrypted SQLite, saving off by default | Limits how much health data stays on the device |
| Process design | One process first, a worker process in Phase 5 | Gets a working pipeline sooner |

## Open decisions

| Decision | Options | How to decide |
|---|---|---|
| Windows signing | Microsoft Store, a signing service, or a certificate | Compare current cost and eligibility before Phase 7. Unsigned builds show security warnings. |
