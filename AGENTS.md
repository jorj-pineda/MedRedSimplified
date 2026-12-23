# MedRed Simplified agent guide

MedRed Simplified is a local, open-source desktop app that explains discharge papers and lab results in plain language. The user drops in a PDF or photo; the app rewrites confusing medical text simply, highlights instructions and dates, and builds a follow-up checklist. Everything runs on-device — no documents or health data leave the machine.

## Core principles

1. **Fully on-device.** No network calls for OCR, language-model inference, or any document processing. The app must work with the network cable unplugged.
2. **No data leaves the device.** Documents, extracted text, simplified output, and checklists stay in local storage. There is no telemetry, no cloud sync, and no analytics that includes document content.
3. **Open source.** All application code ships under an open-source license (to be chosen — see roadmap.md).
4. **Accuracy over simplicity.** When rewriting medical text, the app must never sacrifice correctness. Every dose, frequency, date, number, unit, and lab value must be preserved exactly.

## Planned stack

The project follows the same Rust + Tauri pattern used in [AutoSubs](https://github.com/tmoroney/auto-subs):

- **Rust backend** — core logic, OCR integration, model inference, checklist extraction.
- **Tauri v2 desktop shell** — lightweight webview wrapping a React (or similar) frontend.
- **On-device OCR** — reads text from PDFs (including embedded text layers) and photos. Candidate engines: Tesseract (via a Rust binding such as `leptess` or `tesseract-rs`), or a smaller neural OCR model. The choice is open.
- **Local language model** — rewrites extracted medical text in plain language. Candidates include quantised models run through `llama.cpp` / `candle` / `mistral.rs`, or an ONNX runtime. The model must fit in RAM on a mid-range laptop and must not require a GPU.
- **Checklist extraction** — pulls out actionable instructions (medications, follow-up appointments, activity restrictions) and their dates from the simplified text.

## Safety rules — health content

This is a health-adjacent app. Every contributor and every coding agent must follow these rules:

1. **Never alter clinical values.** Doses, frequencies, dates, numbers, units, and lab values must be copied verbatim from the source text into the simplified output. Do not round, convert, paraphrase, or approximate them.
2. **Show the original alongside the simplified version.** The UI must let the user see the original extracted text next to (or toggled with) the plain-language rewrite so they can verify accuracy.
3. **Flag uncertainty.** If the model or OCR is unsure about a word, number, or phrase, surface that uncertainty visibly (e.g., highlight it, show a confidence indicator, or leave the original text in place with a note).
4. **Never invent information.** The model must not hallucinate instructions, medications, or follow-up dates that do not appear in the source document.
5. **Show a disclaimer.** Every screen that displays simplified results must include a persistent note: *"This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions."*
6. **No diagnostic claims.** The app explains what the document says; it does not diagnose, recommend treatments, or tell the user whether a lab value is normal.

## Privacy rules — development

1. **No real patient data in the repo.** Never commit actual discharge papers, lab reports, or any document containing Protected Health Information (PHI). This includes screenshots and test fixtures.
2. **Use synthetic fixtures.** Test documents must be clearly synthetic — invented patient names (e.g., "Jane Doe"), invented dates, and plausible but fabricated medical content. Store them in `tests/fixtures/` (once that directory exists).
3. **No PHI in issues, PRs, or logs.** Do not paste real medical text into GitHub issues, pull request descriptions, commit messages, or application logs.
4. **Scrub before sharing.** If a contributor tests with a real document locally, they must never push any artifact (screenshot, log, extracted text) that contains real patient information.

## Project layout (planned)

The repo is new. Once scaffolded, the layout will look roughly like:

```text
.
├── src-tauri/
│   ├── src/              Rust commands, OCR integration, model inference
│   ├── crates/           Extracted crates (ocr-engine, simplifier, checklist)
│   └── resources/        Bundled model weights, OCR data files
├── src/                  Frontend (React or similar)
│   ├── components/       UI components
│   └── views/            Main app views (import, simplified, checklist)
├── tests/
│   └── fixtures/         Synthetic discharge papers and lab reports
├── AGENTS.md             This file
├── roadmap.md            Phased development plan
└── README.md             Project overview
```

## Building and testing (planned)

> These commands do not work yet — the project has not been scaffolded.

```bash
# Install frontend dependencies
cd src/ && npm install

# Run in dev mode (once Tauri is set up)
cd .. && cargo tauri dev

# Run Rust tests
cargo test

# Run frontend type-check
cd src/ && npm run build
```

Mark build/test instructions as **working** only after the corresponding scaffolding PR lands.

## Code style and PR expectations

- **Rust:** follow standard `rustfmt` and `clippy` defaults. Run `cargo fmt` and `cargo clippy` before committing.
- **TypeScript/JavaScript:** use the project's formatter and linter once configured (Prettier + ESLint expected).
- **Commits:** one logical change per commit. Write a short imperative subject line (e.g., "Add PDF text-layer extraction") and a body when the change is non-obvious.
- **Pull requests:** describe what changed and why. If the PR touches safety-critical code (simplification, value extraction, disclaimer display), call that out explicitly.
- **Tests:** add or update tests for any new functionality. For health-content logic, include at least one test that verifies clinical values are preserved exactly.

## Related projects

- **[Patient Side Scribe](https://github.com/jorj-pineda/PatientSideScribe)** — sister project (on-device medical scribe). Being set up in parallel.
- **[AutoSubs](https://github.com/tmoroney/auto-subs)** — Rust + Tauri reference for project structure and conventions.

## See also

- [roadmap.md](roadmap.md) — phased development plan from empty repo to release.
