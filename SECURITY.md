# Security

MedRed Simplified opens medical documents, so a security problem can expose private health information. There is no public release yet. This page describes the code on the `main` branch.

## Report a problem

Open the [Security tab](https://github.com/jorj-pineda/MedRedSimplified/security) and choose **Report a vulnerability**. Only the maintainer sees the report. Do not open a public issue for it.

**Never send a real medical document**, or a screenshot or log from one. Describe the problem with an invented document. Include the version of the app, your version of macOS or Windows, and the steps.

One person maintains this project, so an answer can take a while.

## What the app protects against

| Threat | Protection | Evidence |
|---|---|---|
| A harmful PDF attacks the code that reads it | PDFium runs in a separate process in a sandbox. Tests blocked every way out that we tried, such as the network, the user's files and other programs. The app refuses the PDF if its check of the sandbox fails. | [Tests on macOS and Windows](src-tauri/crates/worker/README.md) |
| A PDF uses up the memory or never finishes | The app limits the number of pages and the amount of text. It also limits the time and memory of the process that reads the PDF. On a Mac, that process can go above the memory limit for a moment. | [Limits](src-tauri/crates/worker/README.md#limits-for-one-document) |
| Text from a PDF runs as code in the window | The window loads scripts only from the app. It cannot use files or the shell itself. | The content security policy in [`tauri.conf.json`](src-tauri/tauri.conf.json) |
| The app sends a document somewhere | v0.1 has no feature that uses the network. CI blocks common networking crates. | [`deny.toml`](src-tauri/deny.toml) and [two checks on a Mac](docs/privacy-checks.md) |
| The app leaves a document behind | It keeps documents and results in memory, and does not save them. It saves only settings, such as the text size. | [Two checks on a Mac](docs/privacy-checks.md) |

## What it does not protect against

- **A damaged PDF.** It can open with missing information and no warning. Always compare with the original document.
- **What the system remembers**, such as the folder of the last PDF. Nobody has checked this yet.
- **Another program that runs as the same user**, or someone who uses the unlocked computer. They can already open the PDF.
- **Memory that the system writes to the disk**, and backups. The app does not control either one. The PDF itself also stays where the reader saved it.
- **A fault in the app's main process or in the system's web view.** Only the process that reads PDFs has the strict sandbox. The rest of the app runs with the rights of the user.
- **A changed download.** The app has no paid certificate yet, so the system cannot confirm who made it. The checksums show a damaged file, but someone who can change the release can change them too.

## Differences between macOS and Windows

- **macOS:** The sandbox denies everything that the reader process does not need. The privacy checks ran only here.
- **Windows:** The reader process runs in an AppContainer without permissions. It can still read system files, and files that the user or a program has opened to every container. It can also talk to some system services. CI tests it on Windows Server. Nobody has tested it on Windows 11, and nobody has checked there for leftover text or network traffic.

Reading scans and translating are not part of v0.1. Reading scans has no process of its own yet.
