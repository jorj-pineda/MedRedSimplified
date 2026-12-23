# MedRed Simplified

A local, open-source app that explains discharge papers and lab results in plain language and builds a follow-up checklist — all on your device.

## The problem

Patients leave appointments with confusing discharge papers and lab results and no clear picture of what to do next. Medical jargon, dense formatting, and unfamiliar abbreviations make it hard to follow instructions correctly.

## What this app does

Drop in a PDF or photo of a discharge summary or lab report. MedRed Simplified:

1. **Extracts the text** using on-device OCR (or the PDF's embedded text layer).
2. **Rewrites it in plain language** using a local language model — no cloud, no data leaving your machine.
3. **Highlights instructions and dates** so you can see what matters at a glance.
4. **Builds a checklist** of medications, follow-up appointments, and things to watch for.

You can view the simplified version side-by-side with the original, export or print the results, and check off items as you complete them.

## Why local

Personal health information is sensitive. MedRed Simplified processes everything on your device:

- No documents are uploaded anywhere.
- No network calls are made during OCR, simplification, or checklist extraction.
- The app works fully offline.

## Current status

**Early development.** The repository contains documentation and planning files. Application code has not been written yet. See [roadmap.md](roadmap.md) for the development plan.

## Planned stack

- **Rust** backend for OCR, model inference, and checklist extraction
- **Tauri v2** desktop shell with a web-based frontend
- **On-device OCR** (engine TBD — evaluating Tesseract and neural alternatives)
- **Local language model** (model TBD — evaluating small quantised models that fit in ≤ 4 GB RAM)
- **Desktop first** (macOS, Windows, Linux), then mobile via Tauri

## Existing alternatives

| App | Scope | Local? | Checklist? | Open source? |
|---|---|---|---|---|
| After Visit | Discharge summaries | Yes (iPhone) | No | No |
| Localabs | Lab reports only | Yes (iPhone 15 Pro+) | No | No |
| Patiently AI | General | Partial (strips IDs locally, processes in cloud) | No | No |
| Clara Health | Aftercare instructions | No (cloud) | Yes | No |
| MyDischarge | Discharge papers | No (sends to external AI) | No | Yes (Android) |
| **MedRed Simplified** | Discharge papers + lab reports | **Yes (fully on-device)** | **Yes** | **Yes** |

## Related projects

- [Patient Side Scribe](https://github.com/jorj-pineda/PatientSideScribe) — sister project: an on-device medical scribe.
- [AutoSubs](https://github.com/tmoroney/auto-subs) — the Rust + Tauri project whose conventions this repo follows.

## Contributing

Contributions are welcome once the project is scaffolded. See [AGENTS.md](AGENTS.md) for safety rules, privacy rules, and code conventions. See [roadmap.md](roadmap.md) for what needs building.

**Important:** never commit real patient documents or any Protected Health Information. Use synthetic test data only.

## License

Not yet chosen. See the [open decisions table in roadmap.md](roadmap.md#open-decisions).

## Disclaimer

MedRed Simplified is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.
