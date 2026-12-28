# Sandboxed workers

This crate also runs [the language model](#the-language-model) in a process of its own. The rest of this page is about PDFs.

It reads PDFs with the `extraction` crate in a separate process, and blocks every way out that we tried. The app uses it on macOS and Windows. [Windows](#windows) lists what differs. Everything else on this page is about macOS, unless it says otherwise.

The app does not ship a second program. It starts itself again with `--read-pdfs`, and [`reader.rs`](../../src/reader.rs) answers with the code of this crate before anything else in `main`. The programs in `src/bin/` are for tests and measurements. `medred-worker` does the same as the app with `--read-pdfs`, and only the others can choose another profile.

CI runs the tests on macOS and Windows. The numbers below are from an M1 Pro with 16 GB of RAM.

## What works

A test in `tests/` covers each point, unless the point says otherwise.

- **Same output.** For both fixtures, every token, mark, position, and pixel matches a direct call to the crate. Six invented PDFs with fonts that the file does not contain also match, and so do a page of turned and mirrored text and the text of 200 dense pages.
- **The app checks the sandbox itself.** Before `Worker::start` returns, the app asks macOS whether the worker may read files, write files, use the network, look up services, or start programs. It refuses the worker unless every answer is the expected one. It also refuses a worker that already has a child process, because the child could read from the same pipe.
- **Every tested route is blocked** after the worker read a document: TCP, UDP, DNS, child processes, the services that open links, the clipboard, Darwin notifications, and reading or writing files. Each route worked without the sandbox. Under a profile that blocks only the network, the other routes stay open, as they should.
- **Nothing waits forever.** Starting, opening, drawing, and finishing each have a time limit, which also covers sending the document. Cancelling works at any time after the start. After a time limit or a message that makes no sense, the worker is dead and refuses further requests.
- **A worker that uses more than 1 GB of memory is killed.** The app measures this itself every 0.1 seconds, so the worker can go above the limit for a moment.
- **The real app program works as the worker too.** A test in [`reader_process.rs`](../../tests/reader_process.rs) starts it, and the app's check accepts its sandbox. By hand, it had the same open files as `medred-worker` before it got a document. The route tests use only the small programs.
- **Failures stay in the worker.** The app gets an error for a killed worker and a damaged PDF. The worker stops by itself when the app dies, even while PDFium is busy.
- **Nothing that the worker prints reaches the app's logs.** Its error output goes to `/dev/null`.

| Release build, median (range) | Discharge summary, 20 runs | Lab report, 20 runs | 200 dense pages, 5 runs |
|---|---|---|---|
| Start, until the app has checked the sandbox | 15 ms (15 to 265) | 15 ms (15 to 18) | 16 ms (15 to 17) |
| Read all text | 71 ms (71 to 80) | 45 ms (45 to 84) | 7.7 s (7.7 to 7.7) |
| Draw page 1 | 13 ms (12 to 14) | 14 ms (12 to 15) | 14 ms (14 to 14) |
| Peak memory of the worker (physical footprint) | 61 MB (61 to 63) | 61 MB (61 to 63) | 102 MB (101 to 105) |

Measured on December 26, 2026, with macOS 26.7.3. The 265 ms start is probably the first run of a new program. The time limits are 10 s to start, 180 s to open, 20 s to draw, and 2 s to finish. They are guesses with a wide margin, because the slowest invented document took about 18 s to read. Nobody has tried them on a slow Mac.

The table shows `medred-worker`. The app program needs 21 ms to start (21 to 844 in 10 runs), and the rest is the same. Large images need more memory. The highest peak in four invented scans was 208 MB, for a file of 104 MB.

### Memory of the whole app

| Packaged app without a model, one run each | Start screen | Discharge summary, 2 pages | 200 pages with 250 cells each, all shown |
|---|---|---|---|
| App | 26 MB | 95 MB | 80 MB |
| Reader process | | 60 MB | 75 MB |
| The three processes of the web view | 49 MB | 119 MB | 377 MB |
| All together | 75 MB | 274 MB | 532 MB |
| Sum of the peaks | 117 MB | 317 MB | 640 MB |

Measured on December 28, 2026, with `footprint`, on an M1 Pro with 16 GB and macOS 26.7.3. A temporary build opened the file and turned the pages, four each second. The first two columns are from before the change below. Nobody has measured a computer with 4 GB, or Windows.

Before December 28, the app itself grew to about 800 MB in the long document. The buffer for each page image grew as the bytes arrived, and macOS did not use the old pieces again. Now the app reserves the whole length first. The length has a limit for each kind of answer, so a harmful PDF cannot reserve more.

## Limits for one document

| | Limit | 200 dense pages |
|---|---|---|
| Pages | 200 | 200 |
| Lines | 100,000 | 22,000 |
| Tokens | 1,000,000 | 440,000 |
| Text | 8.4 MB | 1.4 MB |
| Unread areas | 20,000 | 0 |
| Changed form rows | 20,000 | 0 |

Each dense page has 110 lines of 20 short words in 5-point print. The largest answer that the app accepts is 31 MB, and decoding it took about 100 MB of memory. The test allows 200 MB. A document above a limit ends with `Stopped`, so the app only says that it could not read the PDF.

The app also refuses page sizes that are not between 0 and 14,400 points, boxes that are inside out or more than 16 million points away, and control characters. It accepts `U+FFFD`, which the reader uses for unknown characters.

## What needs care

- **`sandbox_check` is a private macOS function.** Apple does not document it or promise to keep it, and the Mac App Store may reject an app that uses it. If it is missing or answers differently, the app refuses every document, so a macOS update could stop the app from working. A test covers wrong answers. No test covers a macOS without the function.
- **The check asks 16 questions, not all possible ones.** A profile with one unusual hole, such as a connection to a single address, would pass.
- **The sandbox does not close connections that exist when it starts.** Every program starts with a few open connections to macOS services. One of them, for Darwin notifications, passes 64 bits at a time to any program on the same Mac, but not to the network. `deny default` did not stop it. The app now takes away the port that leads to these services before the worker program starts, and the notification no longer arrives. The app's check cannot see this step.
- **Do not block Mach messages in the profile.** That also stops notifications, but macOS uses the same calls to manage memory. The worker crashed after it read 200 dense pages.
- **`(deny default)` alone gives wrong pages without an error.** PDFium looks for system fonts when a PDF first needs one. If it cannot read them, a Chinese test page is blank. By hand, we also saw text positions change in both fixtures.
- **PDFium remembers fonts between documents.** A PDF with an unknown font looked different after other PDFs were opened in the same process. One worker for each document avoids it. No test covers this.
- **Damage inside a page is still silent.** One damaged PDF opened with 91 fields instead of 316, the same as a direct call.

## Smallest profile for PDFium

[`src/worker.sb`](src/worker.sb) holds it. Removing the second `allow` rule fails the tests. By hand, removing the first rule, or allowing only the font data and not its metadata, also changed the pages.

```scheme
(version 1)
(deny default)
(allow file-read-data file-read-metadata (subpath "/System/Library/Fonts"))
(allow file-read-metadata (literal "/System/Library"))
```

PDFium also looks in `/Library/Fonts`. Leaving it out changed nothing here, but a PDF that needs a font installed there will look different.

## Limits of the evidence

- **The browser test is indirect.** The worker cannot reach five Apple services for links and apps, and Apple's library cannot find a browser from inside it. No test asks macOS to open a link, because the control would open the user's browser. The earlier experiment did, under `(deny default)`, and no link opened. One run of this test leaves a crash report of the probe in Console.
- **The clipboard test is direct.** It writes to a clipboard with its own name and reads it from another process. It does not touch the user's clipboard, which the same service holds.
- **Internet routes used only this computer.** The sandbox refused them with a permission error. DNS used `localhost` and the resolver's socket.
- **Not tested:** hidden signals such as the timing of the worker's processor use, a signed and notarized app, other macOS versions, Intel Macs, and what a macOS crash report contains.

## Messages

[`src/protocol.rs`](src/protocol.rs) holds the details. Each message has one kind byte, a four-byte length, then the payload.

1. The worker sends `Ready` or `SandboxFailed`. The app then checks the sandbox itself, and sends nothing before that.
2. The app sends `Open(pdf)` once, then `Draw(page)` as needed. Each request gets one answer: `Pages`, `Image`, or `Failed(reason)`.
3. A closed pipe means stop. A separate thread reads requests, so this works while PDFium is busy.
4. To cancel, kill the worker. PDFium cannot stop in the middle of a page.
5. The app treats answers as hostile. Each kind has a size limit that the app checks before it reads the payload, and it checks each count before it reserves memory.

## What the app still needs

- Its own message for a PDF that has too much text or needs too much memory. Today the app says that the file may be damaged.
- After a worker stops while it draws a page, every other page of that document also has no image until the user opens it again.

## The language model

The language model runs in a process of its own, which the app starts with `--run-model`. [`src/model.rs`](src/model.rs) starts it, stops it, and holds its messages. It uses the same sandbox rules and the same check by the app as the PDF worker. The app keeps the values, locks them, and checks each answer. The process gets only locked text, and it can only send text back.

**On macOS, the model loads before the sandbox starts.** The driver of the GPU needs system services and files while the model loads. Afterward, it needs only the connections that are already open. The app sends no text before the sandbox works. So the process does these steps:

1. Check the size and checksum of the model file, and load it. Then compile one tiny new program for the GPU, which opens a connection to Apple's compiler.
2. Give up the port that leads to system services, so that it cannot connect to more of them. [Open connections stay open](#what-needs-care-with-the-model).
3. Start the sandbox, and say that it is ready. The app then checks the sandbox.
4. Translate one text at a time. A new page sends `Stop`, so the model stays loaded. The app kills the process if the model does not stop in 30 seconds, or if the reader leaves while it loads.

**What was measured.** These tests ran by hand on an M1 Pro with the real 5.2 GB model, on December 26 and 27, 2026:

- The Spanish of 12 lines was the same with and without the sandbox, and took the same time (37 seconds).
- The process used 215 MB with the GPU, and 368 MB at most. Without a GPU, it used 3.0 GB at most. These figures leave out the model file, which macOS can drop from memory and read again.
- The real app program translated a page of the invented discharge summary. After something killed the process in the middle of a page, the reader got an error, and the next request loaded the model again.
- macOS compiles each program for the GPU when the model first needs it, and keeps it for each app. A reader who closed the first document while the model loaded could leave macOS with only some of them. Then the process had no connection to the compiler, and it ended at the first sentence, each time. The tiny new program opens that connection in 0.05 seconds. It still worked after the process waited for 75 seconds.
- Three tests repeat this. CI skips them, because they need the model file: two in [`model_process.rs`](../../tests/model_process.rs) and one in [`translation.rs`](../../src/translation.rs).

In CI, a small program without a model takes its place. It covers starting, stopping, time limits, crashes, and answers that are too long. It also covers a missing sandbox, and access to a file and to system services.

### What needs care with the model

- **The model needs the connection to Apple's compiler to stay open.** If it closes, and macOS does not have a program that the model needs, the process ends and the text stays in English. The next process opens a new connection. Only an M1 Pro was tested.
- **Connections that exist when the sandbox starts stay open.** They lead to the GPU, to Apple's shader compiler, and to Darwin notifications. The last one can pass 64 bits at a time to any program on the same Mac, but not to the network. The PDF worker does not have this gap.
- **The process reads the model file before the sandbox starts.** The app accepts only one file, and the process checks its checksum first.
- **The route tests above ran only with the PDF worker.** The model process has the same sandbox, but only a file and a system service were tried from inside it.
- **Nobody has run the real model on Windows this way.** There, the sandbox covers the process from its start, so the GPU may not work. After the app checked the size of the model file, it adds a rule that lets its container read the file, but not run it. If it cannot, such as on some USB sticks and network drives, the model does not load.
- **A sandbox that does not start shows the same message as a model that does not load.**

## Windows

The app starts the worker in an AppContainer without capabilities, and puts it in a job. Windows gives such a process no network, and lets it open only files that every container may read, such as system files and fonts.

**What works on GitHub's Windows Server 2025 machine.** Tests in `tests/` cover each point:

- **Same output** as a direct call, for the same documents as on macOS.
- **Blocked after the worker read a document:** child processes, starting a program through the Windows shell, the clipboard, and reading or writing the user's files. Nothing arrived over TCP or UDP. Each route worked without the sandbox.
- **No document text stays on the computer.** Windows gives every container a folder and settings that it may write to, and that outlive it. The app lets the worker only read them.
- **The worker gets only its two pipes and an empty output.** The test shows that it cannot use another open file of the app.
- **The app checks the sandbox.** It asks Windows whether the worker is in the right container, without capabilities, and in the job. It refuses a process without a container.
- **Time limits, cancelling, and errors** work as on macOS. They also work if another program holds a copy of a pipe. Windows itself refuses more than 1 GB of memory.
- **The worker ends with the app**, also while PDFium is busy.
- **Several apps can start their first worker at once.** Windows returned errors for this before the app used a lock.
- **The real app program works as the worker too.** Its tests passed by hand as a release build as well, which CI does not repeat. That build was ready for a document after about 22 ms (12 starts), including the check of its file permissions.

**What needs care:**

- **Nobody has run this on Windows 11**, on a slow computer, or with an installer. CI uses an administrator. By hand, on GitHub's machine, the app's document tests also passed as a new user without administrator rights, with the app copied to "Program Files" and to that user's `AppData\Local`.
- **Windows keeps a folder and settings for the container** in `AppData\Local\Packages` and the registry. They hold no document text, but an uninstaller should delete them.
- **The tests try selected routes,** like on macOS. They do not prove that no other route exists.
- **The app changes the permissions of its own files if it must.** The worker has to read its program and the PDFium library. Files in "Program Files" already allow this. In other folders, the app adds a rule for this container to these two files. It opens no PDF where that is impossible, such as on many USB sticks, network drives, and read-only disks.
- **There is no test for DNS**, because Windows answers for the computer's own name even in the sandbox. A real lookup was blocked in [the earlier experiment](../../../docs/network-blocking.md#windows-server-2025).
- **No test asks Windows to open a link.** The shell test starts `curl` through the same function.
- **An AppContainer can still read system files**, and files that the user or a program has opened to every container. It can also talk to some system services. A stricter kind exists ("less privileged"). Nobody has tested PDFium in it.
- **Not measured:** memory on Windows, and the time to read and draw documents there.
