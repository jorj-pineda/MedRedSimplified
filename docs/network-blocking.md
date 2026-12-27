# Blocking network access for document processing

The app must read documents in a process that cannot send them anywhere. This page records what macOS and Windows blocked in a December 2026 experiment, and what the worker process should use.

The app does not use any of this yet. The [`worker` crate](../src-tauri/crates/worker/README.md) reads PDFs this way on macOS.

## Decision

- **macOS.** Start from a sandbox profile that denies everything, then allow only what the worker needs. Blocking the network alone is not enough.
- **Windows.** Run the worker in an AppContainer with no capabilities. It needs no administrator rights.
- **Both.** Send the document to the worker through a pipe, and receive the result through a pipe. The worker does not need to open the user's files.

## Results

A small test program tried each route with and without a sandbox. "Works" means that data could get out. Every route worked without a sandbox, so each "blocked" result comes from the sandbox.

### macOS 26.7.3

| Route | Deny network only | App Sandbox | Deny by default | Deny by default, GPU allowed |
|---|---|---|---|---|
| TCP to this computer | Blocked | Blocked | Blocked | Blocked |
| TCP to the internet | Blocked | Blocked | Blocked | Blocked |
| UDP to the internet | Blocked | Blocked | Blocked | Blocked |
| DNS lookup | Blocked | Blocked | Blocked | Blocked |
| Child process to the internet | Blocked | Blocked | Blocked | Blocked |
| Ask the browser to open a link | **Works** | **Works** | Blocked | Blocked |
| Read a file outside the sandbox | Works | Blocked | Blocked | Blocked |
| Run code on the GPU | Works | Not tested | Fails | Works |

The browser row matters most. The worker has no network access, but it can ask macOS to open a link such as `https://example.com/?text=...`. The browser then sends the text. Apple's App Sandbox without a network entitlement allows this too.

Under "Deny by default", the test program crashed when it asked macOS to open a link. No link opened. The blocked file read comes from a run without that step.

This profile blocked every route and still ran a small Metal program on an M1 Pro:

```scheme
(version 1)
(deny default)
; The graphics driver, the system files it reads, and Apple's shader compiler.
(allow iokit-open*)
(allow sysctl-read)
(allow file-read-metadata)
(allow file-read* (subpath "/System"))
(allow mach-lookup (xpc-service-name "com.apple.MTLCompilerService"))
```

### Windows Server 2025

| Route | AppContainer, no capabilities | AppContainer with `internetClient` |
|---|---|---|
| TCP to this computer | Blocked | Blocked |
| TCP to the internet | Blocked | Works |
| UDP to the internet | Blocked | Works |
| DNS lookup | Blocked | Works |
| Child process to the internet | Blocked | Works |
| Ask the browser to open a link | Blocked | Blocked |
| Read a file outside the sandbox | Blocked | Blocked |

For UDP, "Blocked" means that no reply arrived. The experiment did not capture packets to see whether the request left the computer.

The second column is a check on the first. Adding one capability restored internet access, so its absence is what blocks the internet routes.

## Limits

- **The experiment ran on GitHub's Windows Server machines.** Nobody has run it on Windows 11 yet.
- **GPU use inside an AppContainer is not tested.** GitHub's machines have no suitable GPU. If it fails, the Windows worker may have to use the CPU.
- **`sandbox_init` is deprecated.** Apple still ships it, but a future macOS version could remove it. The app must refuse to process documents if the sandbox does not start.
- **The Mac App Store requires the App Sandbox.** A store release would need both sandboxes, and nobody has tested them together.
- **The sandbox covers only the worker.** The main app also holds the document, and it needs network access for the model download.
- **Blocked routes are the ones we tried.** The results do not prove that no other route exists.
- **The GPU test used a tiny program.** Later, `llama.cpp` ran under "Deny by default" without any of these GPU permissions, because it loads the model first. See [the language model](../src-tauri/crates/worker/README.md#the-language-model).

## Rules for the worker

1. Start the sandbox before the worker receives any document data.
2. Stop with an error if the sandbox does not start. Never continue without it.
3. On Windows, let the worker inherit only its own pipes.
4. Keep these routes as automated tests on both platforms, including the browser route.
5. Run each route without the sandbox too, and fail the test if that control does not work.

## Run the experiment again

The test program is not part of the app. It stays on the `experiment/network-blocking` branch, at commit [`21dd1d6`](https://github.com/jorj-pineda/MedRedSimplified/tree/21dd1d6881c22777d7b0658320c921588d6938e0/experiment).

```bash
git switch experiment/network-blocking
cd experiment
cargo run --release           # Skips the browser route
cargo run --release -- --full # Opens browser tabs. On a Mac, run ./make-app-sandbox.sh first.
```

The program contacts `1.1.1.1` and looks up a random name under `nip.io`. It sends no personal data.
