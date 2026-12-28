# Traces that the app leaves

These tests look for text of a document outside the app, on a Mac. The first ran on 2026-12-27 with Spanish and the language model. The second ran on 2026-12-28 with the English reader that v0.1 will be. Neither tested the release itself, which needs its own test in [Phase 6](../roadmap.md#phase-6-evaluation-on-synthetic-data).

## The English reader

The search found no text of the documents in the files that changed, in the crash reports, or in the system log. It saw no network connections.

| What happened to the app                                                                | Files with text of a document | Crash report with text | Network connections |
| --------------------------------------------------------------------------------------- | ----------------------------- | ---------------------- | ------------------- |
| The window closed, after the question                                                   | None                          | No report              | None seen           |
| AppleScript asked it to quit                                         | None                          | No report              | None seen           |
| It crashed                                                                              | None                          | No                     | None seen           |
| The process of its window crashed                                                       | None                          | No                     | None seen           |
| It replaced a document, stopped opening another, and closed the last, and stayed open   | None                          | No report              | None seen           |

After each of these, none of the PDF reader processes from the last look at the app was still running.

- The app was a release build of commit `b7e3f41` in its Mac package, with its own name and data folder. A temporary change opened invented PDFs on its own and pressed the app's own buttons. It is not in the repository.
- The build recorded what its window held. The text of the document and the picture of its page were there before each ending. In the run that closed the last document and kept the app open, neither was there afterward.
- The search worked as in the first test. It found a file put there on purpose. It also found a dose that an extra run wrote into the app's web storage by mistake.
- The script listed the connections of the app, its reader and WebKit about twice a second. It stopped just before each scripted quit or crash, so it could miss a short connection, or one while the app ended. This test did not count bytes.
- The screen of the Mac was locked, so nobody saw the window.

The [limits of the first test](#not-tested) apply here too, except that this test used the buttons and the question.

## The build with Spanish and the model

This is the first test.

### Result

The search found no text of the document in the files that changed, in the crash reports, or in the system log. No process of the app sent or received data over the network.

| What happened to the app          | Files with text of the document | Crash report with text | Network connections |
| --------------------------------- | ------------------------------- | ---------------------- | ------------------- |
| It quit                           | None                            | No report              | None                |
| It crashed                        | None                            | No                     | None                |
| The process of its window crashed | None                            | No                     | None                |

In another run, the app opened a document, replaced it with a second one, stopped a third one while it opened, and closed the second. The search ran while the app was still open. It found no text of the three documents, and no network connections. After the close, the reader and the model processes had ended.

When the window process crashed, the reader and the model processes also ended. The app kept running without the document.

### Method

- The app was a packaged release build of commit `0f14b1f`, or `afe1735` for the run with three documents, with its own name and data folder. Two temporary changes made it open a PDF on its own and start in Spanish. They are not in the repository.
- The PDF was invented, with rare names in the text and in the file name. The app opened it and loaded the 5.2 GB Gemma model to translate it. The test did not look at the window, so it does not show that the translation finished.
- After each run, a script searched every file that had changed for these names and for one dose, in UTF-8 and UTF-16. It searched the temporary folders, the log and cache folders of the Mac, and most of the user's `Library` folder. In an extra run, it found a file with one of the names that was put there on purpose.
- The system log had one line with the name of the file. It came from the setting that told the test build which PDF to open.
- The script listed the open files and connections of all six processes again and again during each run, including those of WebKit. In another run, macOS counted the bytes of each process for the whole run. It counted a small download that ran at the same time, and nothing for the app.

### What the app writes

- The path of the model file, and the language that the reader chooses.
- WebKit writes two small databases for websites, and macOS keeps compiled graphics programs. Neither had text of the document.

## Not tested

- **The file picker.** The PDF opened as if the reader had dropped it. macOS may remember the folder that the reader chose last.
- **Memory that macOS writes to the disk**, and backups.
- **Compressed or encrypted files.** The search finds only plain text.
- **Files that existed only for a moment**, and the folders of other sandboxed apps.
- **The contents of network packets.** macOS counted no bytes for the app's own processes. A system service that acts for the app would not show up there.
- **The buttons and questions of the window.** The run with three documents called the code behind them.
- **Windows.**
