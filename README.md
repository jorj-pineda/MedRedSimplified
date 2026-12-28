# MedRed Simplified

MedRed Simplified is an open-source desktop reader for English discharge papers and lab reports. The goal is to help readers understand instructions in plain English or Spanish while keeping the original page in view.

## What works today

The development build opens PDFs and shows the text it finds beside each page. It marks doses, dates and other values, and explains common short forms such as `BID` in plain English. When it cannot explain one, it says so. It asks before you close or replace an open document, because it saves nothing. It does not ask when you log out, shut down, or choose "Quit" in the macOS Dock menu. To make everything larger or smaller, up to 300%, press Command and `+` or `-` on a Mac, or Ctrl and `+` or `-` on Windows. `0` brings back the normal size. The app cannot yet rewrite sentences in plain English, read scans or photos, or show a checklist.

A development build can also show the interface and the explanations in Spanish, with `npm run tauri dev -- --features spanish`. v0.1 leaves this out, because nobody with medical experience has reviewed the Spanish yet.

With `--features translation`, a development build can also show plain Spanish below parts of the page. It needs a model file that you download yourself: [gemma-4-E4B_q4_0-it.gguf](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf) (5.2 GB). Save it anywhere on your computer, and choose it when the app asks. The app remembers where the file is. It leaves a part in English when it is not sure where a sentence ends or when a check fails. Most lines about a medicine and many lists also stay in English. **The translations can have errors and are not ready for a release.** See the [test results](docs/translation.md).

Text extraction can miss form fields, split fractions or mix up table rows. Check the original page. Use invented documents for testing.

## Planned for v0.1

The first release targets Apple Silicon Macs with macOS 13 or later, and Windows PCs. It will be an **on-screen reader** for English PDFs with a reliable text layer. Closing the document will discard the results. Saving, printing, copying results, exporting and photo import are planned for later.

It will highlight values and dates, and explain terms and frequencies in plain English. It does not rewrite sentences. The target is a computer with 4 GB of memory. In one run on a Mac with 16 GB, the app used up to 640 MB for 200 full pages. Nobody has tested a computer with 4 GB yet.

Spanish comes later, after a review by someone with medical experience. So does rewriting sentences in plain English or Spanish. That needs a 5.2 GB language model, and each language must pass its own evaluation first. Scanned pages and checklists will be available only if they pass separate safety checks. See the [roadmap](roadmap.md) and [evaluation plan](docs/evaluation.md).

## Privacy

The current reader processes PDFs locally in memory and has no document library. The [sandbox experiments](docs/network-blocking.md) tested a separate program. A [first check on a Mac](docs/privacy-checks.md) found no leftover document text and no network use by the app's processes. The same checks of the release, and on Windows, are still pending.

The plan is to process documents offline. v0.1 downloads nothing.

## Development

See [Building and testing](AGENTS.md#building-and-testing) in AGENTS.md for the prerequisites and commands.

## Planned stack

- Rust backend with a Tauri v2 and React desktop app
- PDFium for PDFs, and PP-OCRv5 for OCR, with Tesseract as the backup
- Gemma 4 E4B, a small language model from Google, through `llama.cpp`
- Encrypted SQLite for optional saving after v0.1

## Existing alternatives

| App | Scope | Local? | Checklist? | Open source? |
|---|---|---|---|---|
| After Visit | Discharge summaries | Yes (iPhone) | No | No |
| Localabs | Lab reports only | Yes (iPhone 15 Pro+) | No | No |
| Patiently AI | General | Partial (strips IDs locally, processes in cloud) | No | No |
| Clara Health | Aftercare instructions | No (cloud) | Yes | No |
| MyDischarge | Discharge papers | No (sends to external AI) | No | Yes (Android) |
| **MedRed Simplified (planned)** | Discharge papers + lab reports | **Yes (fully on-device)** | Conditional | **Yes** |

## Related projects

- [Patient Side Scribe](https://github.com/jorj-pineda/PatientSideScribe) is a sister project, an on-device medical scribe.
- [AutoSubs](https://github.com/tmoroney/auto-subs) is the Rust and Tauri project whose conventions this repo follows.

## Contributing

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems as [SECURITY.md](SECURITY.md) describes. See [roadmap.md](roadmap.md) for what needs building.

**Important:** never commit real patient documents or any Protected Health Information. Use synthetic test data only.

## License

MedRed Simplified uses the [Apache-2.0 license](LICENSE).

## Disclaimer

MedRed Simplified is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.
