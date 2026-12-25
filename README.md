# MedRed Simplified

A local, open-source desktop app that explains English discharge papers and lab results in plain English or Spanish and builds a follow-up checklist. Your documents stay on your device.

## The problem

Patients leave appointments with confusing discharge papers and lab results and no clear picture of what to do next. Medical jargon, dense formatting, and unfamiliar abbreviations make instructions hard to follow. They are harder still when the papers are in English and the patient reads Spanish.

## What this app will do

Drop in a PDF or a clear photo of a printed discharge summary or lab report. MedRed Simplified will:

1. **Extract the text** from the PDF or with on-device OCR.
2. **Rewrite it in plain English or Spanish** with a local language model.
3. **Highlight instructions, dates, and values** beside the original page.
4. **Build a checklist** of medications, follow-up appointments, and warning signs.

The app will not trust the language model to copy doses, dates, or lab values. Code will lock those values before the rewrite and restore them from the source afterward. If a rewrite fails its checks, you will see the original text instead.

OCR can still misread a page, so always compare important values with the original.

## Privacy

- Documents, extracted text, and results never leave your device.
- Document processing works offline.
- The app has no telemetry or cloud sync.
- The app discards documents when you close them, unless you choose to save them. Saved documents are encrypted.

The language model is a separate 5.2 GB download that you start yourself. You can also import the model from a file, so the app never has to connect to the internet.

## Planned requirements

| | Full mode | Basic mode |
|---|---|---|
| RAM | 8 GB | 4 GB (target) |
| Dedicated GPU | Not required | Not required |
| Text extraction, highlights, glossary, and checklist | Yes | Yes |
| Plain-language rewriting and full Spanish translation | Yes | No |

Nobody has tested full mode on a computer with 8 GB of RAM yet, so this requirement may change.

Version 0.1 will support Windows and Macs with Apple Silicon. Linux and mobile will come later.

## Current status

The project is in early development. The app opens a PDF and shows its text beside the original page, in an English or Spanish interface. It cannot read scans or photos, explain text, or build a checklist yet. The part that reads scans is built and tested, but not connected. See [roadmap.md](roadmap.md) for the development plan.

## Development

See [Building and testing](AGENTS.md#building-and-testing) in AGENTS.md for the prerequisites and commands.

## Planned stack

- Rust backend with a Tauri v2 and React desktop app
- PDFium for PDFs, and PP-OCRv5 for OCR, with Tesseract as the backup
- Gemma 4 E4B, a small language model from Google, through `llama.cpp`
- Encrypted SQLite for saved documents

## Existing alternatives

| App | Scope | Local? | Checklist? | Open source? |
|---|---|---|---|---|
| After Visit | Discharge summaries | Yes (iPhone) | No | No |
| Localabs | Lab reports only | Yes (iPhone 15 Pro+) | No | No |
| Patiently AI | General | Partial (strips IDs locally, processes in cloud) | No | No |
| Clara Health | Aftercare instructions | No (cloud) | Yes | No |
| MyDischarge | Discharge papers | No (sends to external AI) | No | Yes (Android) |
| **MedRed Simplified (planned)** | Discharge papers + lab reports | **Yes (fully on-device)** | **Yes** | **Yes** |

## Related projects

- [Patient Side Scribe](https://github.com/jorj-pineda/PatientSideScribe) is a sister project, an on-device medical scribe.
- [AutoSubs](https://github.com/tmoroney/auto-subs) is the Rust and Tauri project whose conventions this repo follows.

## Contributing

Contributions are welcome. See [AGENTS.md](AGENTS.md) for safety rules, privacy rules, and code conventions. See [roadmap.md](roadmap.md) for what needs building.

**Important:** never commit real patient documents or any Protected Health Information. Use synthetic test data only.

## License

MedRed Simplified uses the [Apache-2.0 license](LICENSE).

## Disclaimer

MedRed Simplified is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.
