# MedRed Simplified agent guide

MedRed Simplified is a local desktop reader for English discharge papers and lab reports. See the [roadmap](roadmap.md#what-works-today) for implemented behavior and the [evaluation protocol](docs/evaluation.md) for release criteria. This guide describes contributor obligations.

## Core principles

1. **Documents never leave the device.** Documents, extracted text, rewritten text, and checklists are processed and stored locally. The app has no telemetry, no analytics, and no cloud sync.
2. **Document processing works offline.** OCR, rewriting, translation, and checklist extraction make no network calls. The only network request the app may make is the model download that the user starts. The user can import a model file instead.
3. **Accuracy comes before simplicity.** The app keeps every dose, frequency, date, number, unit, and lab value exactly as written. If the app cannot verify a rewrite, it shows the original text.
4. **The code is open source.** The project uses the Apache-2.0 license. Dependencies and model weights must have compatible licenses.

## Scope for v0.1

| Area | Decision |
|---|---|
| Platforms | macOS on Apple Silicon and Windows. Linux and mobile come later. |
| Source documents | English PDFs with a reliable text layer. Flag unread pages, including in mixed PDFs. |
| Interface and glossary | English. Public builds leave out Spanish until someone with medical experience has reviewed it. |
| Basic mode | Target 4 GB without a model. Highlight values and dates. Highlighted instructions come later. Keep sentences in English. |
| Full mode | Not in v0.1. Public builds leave out the language model. Later, target 8 GB without a dedicated GPU, and qualify plain English and Spanish separately. |
| Optional features | Keep scans and rules-based checklists disabled until each passes evaluation. Test combinations separately. |
| Session | On-screen only. Defer photos, saving, print, copy, export and model-generated checklist suggestions. |

Do not silently reduce language support or raise hardware requirements. Record Jorge's decision in the [roadmap](roadmap.md) first. Keep development and regression cases separate from the sealed evaluation set. Only the evaluator opens that set after the candidate is frozen.

## Planned stack

The project follows the Rust and Tauri pattern used in [AutoSubs](https://github.com/tmoroney/auto-subs).

- **Rust backend.** It owns import, OCR, value locking, inference, validation, checklist extraction, and storage.
- **Tauri v2 shell with a React frontend.** The frontend has no direct file, shell, or network access. It calls a small set of Tauri commands.
- **PDFium** is the default choice for reading and rendering PDFs. Do not use MuPDF, because its Rust crate uses the AGPL-3.0 license.
- **OCR engine.** Run the PP-OCRv5 mobile models through the `oar-ocr` crate on both platforms, with Tesseract as the backup. Keep the engine replaceable. Do not ship Microsoft's official ONNX Runtime files, because they send telemetry by default. `scripts/check-no-upload.js` finds the code that does it. See [the OCR results](docs/ocr.md).
- **Language model.** Run Gemma 4 E4B through `llama.cpp`, with Qwen3.5 4B as the backup. The file is a 5.2 GB download. Its translations are not good enough to release yet, so only a build with the Cargo feature `translation` contains it. Keep the model replaceable. See [the translation results](docs/translation.md).
- **Storage after v0.1.** Use encrypted SQLite, with the key in the OS keychain.

The app reads each PDF in its own sandboxed process, and runs the language model in another one. OCR has no such process yet. For public builds, run PDF parsing, OCR and inference in sandboxed workers. Refuse processing if the sandbox cannot start.

Use GPU acceleration when it is available, but never require it. Unload the OCR engine before loading the language model.

## Document pipeline

A document contains pages. A page contains tokens with text, position, and OCR confidence. Tokens form segments, and segments contain locked values. Every rewrite and checklist item points back to its source segment.

1. **Extract.** Withhold derived results for unreliable regions. If OCR is disabled, mark unread pages explicitly. When enabled, choose the PDF text layer or OCR for each page. Do not assume that a text layer is correct, because some scans contain a bad one.
2. **Lock values.** Find doses, frequencies, dates, numbers, units, lab values, and drug names. Replace each one with a placeholder before the text reaches the model. Also reword risky phrases from a reviewed list, such as "Hold warfarin" to "Do not take warfarin".
3. **Rewrite.** Give the model one small segment at a time, with the chosen output language.
4. **Validate.** Check that each placeholder appears once and in order, that the output has no new numbers and is not much longer than the source, that negations such as "do not" survive, and that Spanish output has no clear sign of English or of talk about the task.
5. **Restore or fall back.** Put the source values back into a valid rewrite. If validation fails, retry once, then show the original segment with a note.
6. **Build the checklist only when qualified.** Extract items from the original segments, never from the rewritten text.

Give verified and unverified rewrites different Rust types. The interface must accept only verified rewrites.

## Safety rules for health content

Every contributor and every coding agent must follow these rules:

1. **Never alter clinical values.** Copy doses, frequencies, dates, numbers, units, and lab values from the source by code. Do not round, convert, or approximate them. Do not rely on a prompt to preserve them.
2. **Explain frequencies beside the original.** Show the source text with an explanation from the reviewed glossary, such as `BID (twice a day)` or `BID (dos veces al día)`. The model must not write these explanations.
3. **Never show an unexplained English frequency in Spanish output.** Apply this rule in basic mode and to original text shown after a failed rewrite. The English word "once" is also the Spanish word for eleven, so "once daily" can be read as "eleven daily".
4. **Keep dates as written.** Many Spanish readers expect the day first, so `03/04/2026` is ambiguous. Label the date order when the document makes it clear. Otherwise, flag the date as ambiguous. Do not calculate a date from "in 2 weeks".
5. **Show the original beside the rewrite.** For scans and photos, the original is the page image, not only the OCR text. Show the image crop for each value that came from OCR.
6. **Flag uncertainty.** Mark words, numbers, and phrases that OCR or the model could not read or verify.
7. **Never invent information.** The output must not contain instructions, medications, or dates that are absent from the source.
8. **Make no diagnostic claims.** Do not diagnose, recommend treatment, or judge whether a lab value is normal. The app may repeat a printed flag, such as "the report marks this value as high".
9. **Show a disclaimer.** Every screen with results must show this note, or its reviewed Spanish translation: *"This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions."*
10. **Review Spanish safety text.** Jorge must review the glossary, the disclaimer, and all warnings before release. Obtain a second review of dosing phrases and warnings from someone with medical experience before release.

## Privacy rules for the app

1. Keep v0.1 results in memory only. Warn before closing or replacing a document that has results. Explain that the session will be lost.
2. When saving is added, keep it off by default. Encrypt every saved document. Do not ship a version that saves documents unencrypted.
3. Keep document content out of logs, crash reports, and leftover temporary files.
4. Keep the model download code separate from document processing. Verify the checksum of every downloaded or imported model.
5. Do not claim that the operating system blocks network access on a platform until a test of the app proves it there.
6. Follow [the network blocking results](docs/network-blocking.md) when you build the worker process. On macOS, blocking only the network is not enough, because the worker can still ask the browser to open a link.

## Privacy rules for development

1. **Keep real patient data out of the repo.** Never commit a document, screenshot, or fixture that contains Protected Health Information (PHI).
2. **Use synthetic fixtures.** Invent the names, dates, and medical content. Store the files in `tests/fixtures/`, and generate them with `scripts/make-fixtures.py`.
3. **Keep PHI out of issues, pull requests, commit messages, and logs.**
4. **Never push output from a real document.** This rule covers screenshots, logs, and extracted text.

## Project layout

Items marked "planned" do not exist yet.

```text
.
├── src-tauri/
│   ├── src/              App entry point, document.rs, which opens files and answers the frontend, reader.rs, which reads PDFs
│   │                     in a separate process without access to the user's files or the network, page_view.rs, which places
│   │                     the values on each page, segments.rs, which finds the lines that are safe to translate together
│   │                     and the line that each part depends on, doses.rs, which finds the lines about a medicine that do not
│   │                     say if the reader still takes it, model.rs, which runs the language model in a separate process, translation.rs, which sends each verified
│   │                     translation, closing.rs, which asks before the window closes, time_tables.rs, which marks tables that
│   │                     lose their times as text, wrapped_cells.rs, which marks lab rows where a name or unit goes on after
│   │                     the row, side_by_side.rs, which marks two lab tables that share their lines, warning_headings.rs,
│   │                     which marks lists that lose a heading such as "Do not take:", column_tables.rs, which marks tables that the PDF stores by column, page_numbers.rs, which keeps page numbers from being taken for values, and development.rs, a test that reports what the reader finds in the development documents
│   ├── icons/            Placeholder icon: icon.svg and the files generated from it
│   ├── tauri.conf.json   Window, bundle, and content security policy settings
│   ├── tauri.*.conf.json The PDFium library to ship on each platform
│   ├── .cargo/config.toml Tells the build where ONNX Runtime is, and turns its telemetry off
│   ├── deny.toml         Allowed licenses and blocked networking crates
│   ├── licenses.txt      The licenses of everything in the app. It ships with the app, and scripts/licenses.js writes it.
│   ├── crates/
│   │   ├── checklist/    Finds checklist items in the original text with rules
│   │   ├── extraction/   Reads text and its position from PDFs, and draws their pages
│   │   ├── locking/      Protects values and risky phrases, and checks rewrites. Holds the glossary.
│   │   ├── ocr/          Reads text and its position from page images, and marks what needs care
│   │   ├── rewriting/    Runs the language model, checks each translation, and falls back to the original
│   │   └── worker/       Reads PDFs, and runs the language model, in separate processes that cannot reach the network or the
│   │                     user's files
│   │                     Planned crate: storage
│   ├── ocr-files/        Downloaded OCR models and ONNX Runtime library, not committed
│   └── pdfium/           Downloaded PDFium library, not committed
├── src/                  React frontend
│   ├── strings.ts        English and Spanish interface text
│   ├── backend.ts        The only file that calls the Rust backend
│   ├── useZoom.ts        Makes everything larger or smaller, with shortcuts or buttons
│   ├── components/       Planned: UI components
│   └── views/            Document and page views, the translation of a page, the disclaimer, the licenses, and the question before closing. Planned: checklist view
├── tests/
│   ├── check-boxes.json  Marks that the Rust and frontend tests both read
│   ├── development/      Invented whole documents with expected answers, to find problems in the reader
│   └── fixtures/         Synthetic discharge summary and lab report, with expected values and fake scans
├── scripts/              CI checks, the PDFium and OCR downloads, and the generators of the test and development documents
├── .agents/skills/       Skills for coding agents: verify-medred-simplified drives the real app on a Mac
├── .claude/skills/       Links to the same skills, because Claude Code looks only here
├── .github/workflows/    CI workflow
├── index.html            Frontend entry page
├── package.json          Frontend dependencies and npm scripts
├── docs/                 Design notes, experiment results, and the images of the README
├── AGENTS.md             This file
├── CONTRIBUTING.md       How to report problems and send changes
├── SECURITY.md           Threats, protections, and how to report a security problem
├── roadmap.md            Release scope and milestones
└── README.md             Project overview
```

## Building and testing

These commands work on an Apple Silicon Mac. CI runs the checks and the release build on macOS and Windows. Nobody has tested `npm run tauri dev` on Windows yet.

Install these tools first:

- Node.js 24.15 or later in the 24 series, 22.22.2 or later in the 22 series, or 26 or later
- Rust 1.95 or later, with `rustfmt` and `clippy`
- The [Tauri system dependencies](https://v2.tauri.app/start/prerequisites/) for your platform. On macOS, install the Xcode Command Line Tools.
- [CMake](https://cmake.org/download/), to build `llama.cpp`. On Windows, also install [LLVM](https://github.com/llvm/llvm-project/releases). The first build takes a few minutes.
- [uv](https://docs.astral.sh/uv/), to download the OCR files and to draw the test documents. It runs the Python scripts.

Run these commands from the repository root:

```bash
npm ci                             # Install frontend dependencies
node scripts/fetch-pdfium.js       # Download the pinned PDFium library. The app does not build without it.
uv run scripts/fetch-ocr.py        # Download the pinned OCR models and ONNX Runtime. The `ocr` crate does not build without them.
npm run tauri dev                  # Run the app with hot reload
npm run tauri dev -- --features spanish     # The same, with the Spanish that v0.1 leaves out
npm run tauri dev -- --features translation # The same, with Spanish and the language model
npm run tauri build -- --no-bundle # Build the release binary without an installer

npm test                           # Run frontend tests
npm run typecheck                  # Check types
npm run lint                       # Run ESLint and fail on any warning
npm run format                     # Format files with Prettier
npm run format:check               # Check formatting
npm run build                      # Check types and build the frontend
```

Run these commands from `src-tauri/`:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked # Needs the PDFium library and the OCR files
```

Run cargo from `src-tauri/`, because `src-tauri/.cargo/config.toml` tells it where ONNX Runtime is. To see what the `ocr` crate reads in a PNG file, use this command. It prints the text, so use invented text only:

```bash
cargo run --release -p ocr --example read -- ../tests/fixtures/scans/lab-report-1-noisy.png
```

To test the model in its own process, run these from `src-tauri/`. CI cannot, because they need the model file:

```bash
cargo build --release --features translation
MEDRED_MODEL=<model.gguf> cargo test --release --features translation --test model_process -- --ignored
MEDRED_MODEL=<model.gguf> cargo test --release --features translation --bin medred-simplified real_model -- --ignored # Only on a Mac
```

After any change to ONNX Runtime, check that it cannot upload usage data. CI does this on both platforms:

```bash
node scripts/check-no-upload.js src-tauri/ocr-files/libonnxruntime.a # On Windows: onnxruntime.lib
```

To test a change to the prompt, the model, or the checks, download [gemma-4-E4B_q4_0-it.gguf](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf) (5.2 GB) and translate a text file. The command prints the text, so use invented text only:

```bash
cargo run --release -p rewriting --example translate -- <model.gguf> ../tests/fixtures/discharge-summary.txt
```

The app leaves out Spanish unless you add `--features spanish`, and the language model unless you add `--features translation`, which includes Spanish. CI runs Clippy and the tests of the app both ways, so do the same after a change to the app.

To build the download for a Mac as a release does, run these. The app inside has no paid certificate, so another Mac warns about it:

```bash
npm run tauri build -- --bundles app
scripts/package-macos.sh 0.1.0 dist-release
```

[The release workflow](.github/workflows/release.yml) does this on both platforms, and with the app from each download, it reads a PDF and checks that Spanish is off. A tag such as `v0.1.0` also creates a draft release with [these notes](docs/release-notes.md). The tag must match the version in `src-tauri/Cargo.toml`. Only push a tag, or publish a draft, when Jorge asks.

Pull requests also run a dependency check. To run it locally, install [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) and use these commands:

```bash
cargo deny --manifest-path src-tauri/Cargo.toml --workspace check # Rust licenses, networking crates, and advisories
node scripts/check-npm-licenses.js                                # Licenses of npm packages that ship in the app
```

After any change to a Rust or npm package or to PDFium, write the file with the licenses that ships with the app. It needs `npm ci` and the PDFium library. If a package has no license text, find it at its source, and add it to `scripts/licenses/`. CI checks that the file is up to date:

```bash
node scripts/licenses.js # With --check, it only compares the file
```

`src-tauri/deny.toml` blocks common networking crates. Do not remove an entry to make a check pass. The model download is the only feature that may need an exception.

To change the test documents or the fake scans, edit `scripts/make-fixtures.py`, then run it:

```bash
uv run scripts/make-fixtures.py # Write the PDFs, fake scans, expected text, and expected values
```

To see what the reader gets right and wrong in the [development documents](tests/development/README.md), run this from `src-tauri/`. The [baseline](docs/development-baseline.md) explains the report. To change the documents, edit `scripts/make-development-documents.py`, and run it with `uv run` from the repository root:

```bash
cargo test --locked --bin medred-simplified development -- --nocapture
```

To prove a change in the real app on a Mac, use the [verification skill](.agents/skills/verify-medred-simplified/SKILL.md). It starts a separate copy of the app, drives it, and captures evidence. When a change adds, moves or renames something that a reader uses, update its [feature map](.agents/skills/verify-medred-simplified/features/README.md) too.

Mark a command as working only after the pull request that makes it work lands.

Development machines are an M1 Mac with 16 GB of RAM and a Windows PC with 32 GB of RAM and an RTX 4070. Neither one represents the minimum hardware. Nobody has tested a real 8 GB computer with the 5.2 GB model yet. Test full mode with the GPU disabled and memory limited to 8 GB, and test basic mode with memory limited to 4 GB.

## Working rules for agents

1. **Discuss before building.** During a design discussion, do not write code or change files unless Jorge explicitly asks.
2. **Do not commit or push unless Jorge asks.**
3. **Jorge Pineda is the only commit author.** Do not add an agent as an author or co-author, and do not add a `Co-Authored-By` line for one. This rule overrides the default behavior of any tool.
4. **Mention LLM assistance in the pull request description**, not in commits.

## Code style and pull requests

- **Rust.** Run `cargo fmt` and `cargo clippy` before each commit. Prefer plain structs, enums, and functions over macros, complex generics, and lifetimes. Explain non-obvious Rust in the pull request.
- **TypeScript.** Run `npm run format` and `npm run lint` before each commit.
- **Commits.** Make one logical change per commit. Write a short imperative subject line, such as "Add PDF text-layer extraction". Add a body when the change is not obvious.
- **Pull requests.** Describe what changed and why. Call out any change to value locking, rewriting, validation, the glossary, or the disclaimer.
- **Tests.** Test all new behavior. For health content, include at least one test that checks clinical values in each affected output language.

## Related projects

- [Patient Side Scribe](https://github.com/jorj-pineda/PatientSideScribe) is a sister project, an on-device medical scribe.
- [AutoSubs](https://github.com/tmoroney/auto-subs) is the reference for Rust and Tauri project structure.

## See also

- [roadmap.md](roadmap.md) defines release scope and milestones.
