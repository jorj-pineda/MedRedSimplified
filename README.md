# MedRed Simplified

MedRed Simplified is an open-source desktop app that helps you read English discharge papers and lab reports. It shows the original page next to its text, marks doses, dates and other values, and explains common short forms such as `BID` in plain English. Your documents stay on your computer.

![An invented discharge summary in the app. The original page is on the left. On the right is its text, with "by mouth, three times a day" next to "PO TID". The dose 500 mg is selected and has a box on the original page.](docs/images/discharge-summary.png)

**This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.**

**There is no download yet.** v0.1 is in development. Until then, you can [build the app yourself](#development). Please test it only with invented documents.

## How to use it

1. Drop a PDF on the window, or choose one from your computer.
2. Read the text beside the original page, or below it in a narrow window. The app adds short explanations in parentheses.
3. Select a marked value to see where it is on the original page. If the app cannot show the place, it says so.
4. Compare what matters with the original page. If the app says "not clear", ask your care team.

To make everything larger, up to 300%, use the buttons, or press Command and `+` on a Mac, or Ctrl and `+` on Windows.

![An invented lab report in the app. The result 11.8 is selected in the text and has a box in the table on the original page. Next to the dates, the app says that it is not clear which number is the month.](docs/images/lab-report.png)

## What it needs

- A Mac with Apple Silicon (M1 or later) and macOS 13 or later, or a PC with Windows 11.
- An English PDF with text that you can select, up to 100 MB and 200 pages.
- The goal is a computer with 4 GB of memory, but nobody has tested one yet. In one run on a Mac with 16 GB, the app used up to 640 MB for 200 full pages.

Nobody has tried the app by hand on Windows yet. Automatic tests run on Windows Server.

## What it cannot do

- **It can miss text, mix up table rows, or separate a dose from its time or its label.** It marks many of these places, but not all. Always check doses and times on the original page. When they differ, trust the original page.
- **It cannot read scans or photos.** It says which pages it could not read.
- **It explains values and short forms, not sentences.** It does not say whether a result is good or bad.
- **It does not mark every value, and it does not mark instructions** such as "Do not drive".
- **It does not save, print or export.** It asks before you close an open document, but not when you log out, shut down, or choose "Quit" in the macOS Dock menu.

Spanish and plain-English sentences are planned for later. See the [roadmap](roadmap.md).

## Privacy

The app reads documents in memory on your computer, and saves no part of them. It downloads nothing. [Two checks on a Mac](docs/privacy-checks.md) found no leftover document text and no network use by the app's processes. The same checks of the release, and on Windows, are still pending. [SECURITY.md](SECURITY.md) says what the app protects against and what it does not.

## Development

See [Building and testing](AGENTS.md#building-and-testing) in AGENTS.md for the prerequisites and commands.

Two parts are in the code but not in v0.1:

- **Spanish interface and explanations:** `npm run tauri dev -- --features spanish`. Nobody with medical experience has reviewed the Spanish yet.
- **Spanish translation:** `npm run tauri dev -- --features translation`. It needs a model file that you download yourself: [gemma-4-E4B_q4_0-it.gguf](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf) (5.2 GB). Choose it when the app asks. The app leaves a part in English when it is not sure where a sentence ends or when a check fails. **The translations can have errors and are not ready for a release.** See the [test results](docs/translation.md).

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
