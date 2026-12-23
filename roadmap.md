# MedRed Simplified — Roadmap

A phased plan from empty repository to a released desktop app and eventual mobile support. Each phase has concrete milestones; check them off as they land.

---

## Phase 0 — Project setup

> Goal: a buildable skeleton with CI, documentation, and synthetic test data.

- [x] Create repository and add initial documentation (AGENTS.md, roadmap.md, README.md)
- [ ] Choose and add an open-source license (MIT, Apache-2.0, or GPLv3 — decide before any third-party contributions)
- [ ] Scaffold Tauri v2 project (`cargo tauri init`) with a Rust backend and React frontend
- [ ] Set up `rustfmt`, `clippy`, Prettier, and ESLint configurations
- [ ] Add a `.gitignore` covering Rust, Node, Tauri build artifacts, and model weight files
- [ ] Add a basic GitHub Actions CI workflow: `cargo check`, `cargo clippy`, `cargo test`, and frontend type-check
- [ ] Create `tests/fixtures/` with at least two synthetic documents:
  - A synthetic discharge summary (medications, follow-up dates, activity restrictions)
  - A synthetic lab report (CBC or metabolic panel with invented values)
- [ ] Confirm the app builds and launches as an empty window on at least one platform (macOS, Windows, or Linux)

---

## Phase 1 — File import and text extraction

> Goal: the user can drop in a PDF or photo and the app shows the extracted text.

- [ ] Implement drag-and-drop / file-picker for PDF and image files (PNG, JPEG, HEIC)
- [ ] Extract text from PDFs that have an embedded text layer (no OCR needed)
- [ ] Integrate an on-device OCR engine for scanned PDFs and photos
  - Evaluate Tesseract (via `leptess` or `tesseract-rs`) vs. a neural OCR model
  - OCR must run locally — no network calls
- [ ] Handle mixed documents: use the text layer where available, fall back to OCR for scanned pages
- [ ] Display extracted raw text in a scrollable view
- [ ] Add unit tests: verify text extraction against the synthetic fixtures
- [ ] Show clear error states for unsupported file types, unreadable images, and empty documents

---

## Phase 2 — Plain-language rewriting

> Goal: the app rewrites extracted medical text in simple language using a local model.

- [ ] Choose a local language model and inference engine
  - Candidates: quantised LLaMA/Mistral via `llama.cpp` bindings, `candle`, ONNX Runtime
  - Must fit in ≤ 4 GB RAM and run without a dedicated GPU
- [ ] Bundle or download the model weights on first launch (with a progress indicator)
  - Model files must be stored locally and never uploaded
- [ ] Write a prompt/instruction template that rewrites medical language simply while preserving all clinical values exactly
- [ ] Implement the rewriting pipeline: extracted text → chunked if long → model inference → simplified text
- [ ] Display simplified text alongside the original (side-by-side or toggle view)
- [ ] Add the persistent disclaimer: *"This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions."*
- [ ] Add tests that verify:
  - Doses, frequencies, and units are preserved verbatim after simplification
  - Dates are preserved verbatim
  - Lab values and their units are preserved verbatim

---

## Phase 3 — Checklist extraction

> Goal: the app identifies actionable items and builds a follow-up checklist.

- [ ] Parse simplified text to extract:
  - Medication instructions (drug name, dose, frequency, duration)
  - Follow-up appointments (provider, date/timeframe)
  - Activity restrictions or precautions
  - Warning signs ("call your doctor if…")
- [ ] Build a checklist UI with checkable items grouped by category
- [ ] Preserve the link between each checklist item and its source text (tap/click to see the original)
- [ ] Handle documents that contain no actionable items gracefully (show a "no items found" state)
- [ ] Add tests with the synthetic fixtures to verify checklist accuracy

---

## Phase 4 — Side-by-side view and export

> Goal: polished reading experience and the ability to save or print results.

- [ ] Side-by-side view: original text on the left, simplified text on the right, with synchronized scrolling
- [ ] Highlight mode: color-code instructions, dates, and medication names in both views
- [ ] Export options:
  - Save simplified text + checklist as a PDF
  - Print directly
  - Copy to clipboard
- [ ] Persist past documents locally (encrypted at rest) so the user can review previous imports
- [ ] Allow the user to edit or annotate checklist items (add personal notes)

---

## Phase 5 — Privacy and security hardening

> Goal: verify the app truly keeps everything local and handles edge cases safely.

- [ ] Audit every dependency for network calls — confirm zero outbound connections during document processing
- [ ] Add an integration test that runs the full pipeline with network disabled and verifies success
- [ ] Encrypt local document storage at rest (use the OS keychain for the key where possible)
- [ ] Clear sensitive data from memory after the user closes a document
- [ ] Review model prompts for potential prompt-injection vectors from adversarial document content
- [ ] Write a brief SECURITY.md explaining the threat model and how to report issues

---

## Phase 6 — Evaluation on synthetic data

> Goal: measure quality before release.

- [ ] Create a larger evaluation set: 10–20 synthetic discharge summaries and lab reports covering diverse formats (hospital discharge, urgent care, specialty clinic, various lab panels)
- [ ] Define evaluation criteria:
  - **Value preservation:** every dose, date, lab value, and unit in the original appears unchanged in the output
  - **Completeness:** every actionable item in the document appears in the checklist
  - **Readability:** simplified text scores at or below an 8th-grade reading level (Flesch-Kincaid or similar)
  - **No hallucinations:** the output contains no information absent from the source
- [ ] Run the evaluation and record results in `docs/evaluation.md`
- [ ] Iterate on the model prompt and extraction logic to improve scores
- [ ] Establish a minimum quality bar for release (e.g., 100% value preservation, ≥ 90% checklist completeness)

---

## Phase 7 — Packaging and release (desktop)

> Goal: users can download and install the app on macOS, Windows, and Linux.

- [ ] Finalize the license file
- [ ] Write a complete README with installation instructions, screenshots, and usage guide
- [ ] Set up Tauri bundling for all three desktop platforms:
  - macOS: `.dmg` (universal binary if feasible)
  - Windows: `.msi` or `.exe` installer
  - Linux: `.AppImage` and/or `.deb`
- [ ] Add a GitHub Actions release workflow that builds and publishes installers on tag push
- [ ] Create the first GitHub Release (v0.1.0) with pre-built installers
- [ ] Add a CONTRIBUTING.md for outside contributors
- [ ] Submit to package managers if appropriate (Homebrew cask, winget, etc.)

---

## Phase 8 — Mobile (future)

> Goal: bring the same functionality to phones and tablets using Tauri's mobile support.

- [ ] Evaluate Tauri v2 mobile targets (iOS and Android)
- [ ] Add camera capture as an input source (take a photo of a paper document)
- [ ] Adapt the UI for small screens and touch interaction
- [ ] Evaluate model size and inference speed on mobile hardware
  - May need a smaller or more aggressively quantised model
- [ ] Test OCR quality on phone camera photos (varying lighting, angles, paper quality)
- [ ] Package and distribute:
  - iOS: TestFlight → App Store
  - Android: GitHub release APK → Play Store
- [ ] Consider accessibility features: larger text, screen reader support, high-contrast mode

---

## Open decisions

These choices are recorded here so they aren't forgotten. Resolve them as the relevant phase begins.

| Decision | Options | Notes |
|---|---|---|
| License | MIT, Apache-2.0, GPLv3 | AutoSubs uses MIT. Choose before accepting outside contributions. |
| OCR engine | Tesseract, PaddleOCR, neural model via ONNX | Tesseract is well-understood; neural OCR may be more accurate on messy scans. |
| Language model | LLaMA 3.x quantised, Mistral 7B quantised, Phi-3 mini, Gemma 2B | Must fit in ≤ 4 GB RAM. Test accuracy on medical text. |
| Inference engine | llama.cpp (via Rust bindings), candle, ONNX Runtime | llama.cpp has the widest model support. candle is pure Rust. |
| Frontend framework | React, Solid, Svelte | React matches AutoSubs. Any is fine as long as it works in Tauri. |
| Local storage encryption | OS keychain + AES, SQLCipher, platform-specific | Depends on what Tauri plugins are available. |
