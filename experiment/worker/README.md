# Sandboxed PDF worker for macOS

This prototype reads PDFs with the app's `extraction` crate in a separate process, and blocks every way out that we tried. **The design works on macOS.** The app does not use it yet.

Measured on December 24, 2026, on an M1 Pro with 16 GB of RAM and macOS 26.7.3.

## What works

A test in `tests/` covers each point, unless the point says otherwise.

- **Same output.** For both fixtures, every token, position, and pixel matches a direct call to the crate. Six invented PDFs with fonts that the file does not contain also match, and so do a page of turned and mirrored text and the text of 200 dense pages.
- **The app checks the sandbox itself.** Before `Worker::start` returns, the app asks macOS whether the worker may read files, write files, use the network, look up services, or start programs. It refuses the worker unless every answer is the expected one. It also refuses a worker that already has a child process, because the child could read from the same pipe.
- **Every tested route is blocked** after the worker read a document: TCP, UDP, DNS, child processes, the services that open links, the clipboard, Darwin notifications, and reading or writing files. Each route worked without the sandbox. Under a profile that blocks only the network, the other routes stay open, as they should.
- **Nothing waits forever.** Starting, opening, drawing, and finishing each have a time limit, which also covers sending the document. Cancelling works at any time after the start. After a time limit or a message that makes no sense, the worker is dead and refuses further requests.
- **Failures stay in the worker.** The app gets an error for a killed worker and a damaged PDF. The worker stops by itself when the app dies, even while PDFium is busy.
- **Nothing that the worker prints reaches the app's logs.** Its error output goes to `/dev/null`.

| Release build, median (range) | Discharge summary, 20 runs | Lab report, 20 runs | 200 dense pages, 5 runs |
|---|---|---|---|
| Start, until the app has checked the sandbox | 15 ms (15 to 254) | 15 ms (15 to 15) | 16 ms (15 to 17) |
| Read all text | 16 ms (16 to 24) | 16 ms (16 to 16) | 716 ms (714 to 719) |
| Draw page 1 | 13 ms (12 to 14) | 12 ms (12 to 13) | 15 ms (15 to 16) |
| Peak memory of the worker (physical footprint) | 34 MB (34 to 36) | 34 MB (34 to 34) | 71 MB (68 to 71) |

The 254 ms start is probably the first run of a new program. Another program was using the Mac during these runs. The time limits are 10 s to start, 60 s to open, 20 s to draw, and 2 s to finish. They are guesses with a wide margin, and nobody has tried them on a slow Mac.

## Limits for one document

| | Limit | 200 dense pages |
|---|---|---|
| Pages | 200 | 200 |
| Lines | 100,000 | 22,000 |
| Tokens | 1,000,000 | 440,000 |
| Text | 8.4 MB | 1.4 MB |

Each dense page has 110 lines of 20 short words in 5-point print. The largest answer that the app accepts is 30 MB, and decoding it took 99 MB of memory. The test allows 200 MB. A document above a limit ends with `Stopped`, so the app cannot tell the user why yet.

The app also refuses page sizes that are not between 0 and 14,400 points, boxes that are inside out or more than a million points away, and control characters. It accepts `U+FFFD`, which the reader uses for unknown characters.

## What needs care

- **`sandbox_check` is a private macOS function.** Apple does not document it or promise to keep it, and the Mac App Store may reject an app that uses it. If it is missing or answers differently, the app refuses every document, so a macOS update could stop the app from working. A test covers wrong answers. No test covers a macOS without the function.
- **The check asks 15 questions, not all possible ones.** A profile with one unusual hole, such as a connection to a single address, would pass.
- **The sandbox does not close connections that exist when it starts.** Every program starts with a few open connections to macOS services. One of them, for Darwin notifications, passes 64 bits at a time to any program on the same Mac, but not to the network. `deny default` did not stop it. The app now takes away the port that leads to these services before the worker program starts, and the notification no longer arrives. The app's check cannot see this step.
- **Do not block Mach messages in the profile.** That also stops notifications, but macOS uses the same calls to manage memory. The worker crashed after it read 200 dense pages.
- **`(deny default)` alone gives wrong pages without an error.** PDFium looks for system fonts when a PDF first needs one. If it cannot read them, a Chinese test page is blank. By hand, we also saw text positions change in both fixtures.
- **PDFium remembers fonts between documents.** A PDF with an unknown font looked different after other PDFs were opened in the same process. The app has this problem today. One worker for each document avoids it. No test covers this.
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
- **Not tested:** hidden signals such as the timing of the worker's processor use, a signed and notarized app, other macOS versions, Intel Macs, a PDF that exhausts the worker's memory, and what a macOS crash report contains. The worker has no memory limit.

## Recommended message protocol

Use what [`src/protocol.rs`](src/protocol.rs) does: one kind byte, a four-byte length, then the payload.

1. The worker sends `Ready` or `SandboxFailed`. The app then checks the sandbox itself, and sends nothing before that.
2. The app sends `Open(pdf)` once, then `Draw(page)` as needed. Each request gets one answer: `Pages`, `Image`, or `Failed(reason)`.
3. A closed pipe means stop. A separate thread reads requests, so this works while PDFium is busy.
4. To cancel, kill the worker. PDFium cannot stop in the middle of a page.
5. The app treats answers as hostile. Each kind has a size limit that the app checks before it reads the payload, and it checks each count before it reserves memory.

## Recommended Rust interface

```rust
impl Worker { // One process for one document. Dropping it kills the process.
    fn start(program: &Path, library: &Path) -> Result<Worker, WorkerError>;
    fn open(&mut self, pdf: Vec<u8>) -> Result<Vec<Page>, WorkerError>;
    fn draw(&mut self, page: u32) -> Result<PageImage, WorkerError>;
    fn canceller(&self) -> Canceller; // Usable from another thread
}
enum WorkerError { CannotStart, SandboxFailed, Stopped, TimedOut, Pdf(PdfError) }
```

`Documents` would hold a `Worker` instead of a `PdfReader`. The app should ship only the `worker` program. The other programs in `src/bin/` are for tests and measurements, and only they can choose another profile. The app should also add a memory limit.

## Guesses: llama.cpp with Metal

Nothing here was tested. Use a second worker with its own profile, so that the process that parses PDFs never gets GPU access. Open the model before the sandbox starts, and start from the GPU profile in [the network blocking results](../../docs/network-blocking.md). Check whether `llama.cpp` compiles its GPU code or opens files later. Repeat all route tests with that profile, and compare output with and without the sandbox.

## To test on Windows

Test PDFium in an AppContainer with no capabilities: identical pages, access to `C:\Windows\Fonts` and the PDFium library, inheritance of only three handles, all routes, cancelling, and exit after the parent dies. Unlike macOS, the AppContainer applies from the start, so the library must be readable inside it. Use Windows 11, and test GPU access there.
