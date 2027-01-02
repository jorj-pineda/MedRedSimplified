# OCR results

This experiment compared two engines that read text from scans and phone photos: PP-OCRv5 and Tesseract 5. PP-OCRv5 made far fewer mistakes in doses, dates, and lab values.

The scripts and the output of the first accuracy test are on the [`experiment/ocr`](https://github.com/jorj-pineda/MedRedSimplified/tree/experiment/ocr/experiment) branch. The network checks, the program sizes, and the second test were done separately, and their output is not on the branch. All text was invented. The `ocr` crate now uses the chosen engine, but the app does not use the crate yet. See [The `ocr` crate](#the-ocr-crate).

## Decision

Use **PP-OCRv5**, with the mobile text finder and the English mobile reader. Limit the image that finds the text to 1600 pixels on its longest side.

The plan was to choose Tesseract if the results were close, because Baidu makes PP-OCRv5 and [Texas prohibits Baidu](translation.md#rules-on-chinese-technology) on state-owned devices. They were not close. Tesseract got about eight times as many numbers wrong in the first test, and about four times as many on new pages with its best settings.

Keep the engine replaceable, with Tesseract as the backup. A Texas agency, a public university, or a state-run hospital may be unable to use the app with PP-OCRv5.

**Do not ship Microsoft's official ONNX Runtime files.** PP-OCRv5 needs ONNX Runtime, and the official macOS build sends usage data to Microsoft by default. See [Network use](#network-use).

## Method

- The test had 6 pages: the 3 pages of the two synthetic fixtures, and 3 pages of random doses, dates, and lab values in Helvetica, Times, and Courier.
- A script turned each page into 23 images, 138 in total. They were clean 300 dpi and 150 dpi scans, and three levels each of skew, noise, faded print, blur, JPEG damage, uneven light, and photos at an angle. A fixed seed makes the same images every time.
- The images contain 10,442 clinical values, such as doses, frequencies, dates, lab values, units, and reference ranges.
- Both engines ran from Rust, through the `oar-ocr` 0.12.0 and `tesseract-rs` 0.6.1 crates.
- A second run gave both engines cleaned images. A Python script found the page, evened out the light, removed noise, straightened the page, and enlarged it. The app would need the same steps in Rust.
- The score uses the known position of each line. A value counts as wrong only if the engine misread it, not if the engine put it in the wrong order.

## Results

| Engine and images | Wrong numbers | Other wrong text | Wrong units | Missing values | Wrong characters |
|---|---|---|---|---|---|
| **PP-OCRv5, 1600-pixel limit, raw images** | **52** | **19** | **18** | **17** | **0.22%** |
| PP-OCRv5, full size, raw images | 59 | 50 | 22 | 56 | 0.25% |
| PP-OCRv5, full size, cleaned images | 61 | 109 | 56 | 31 | 0.31% |
| Tesseract, fast model, cleaned images | 410 | 109 | 512 | 9 | 1.40% |
| Tesseract, best model, cleaned images | 553 | 70 | 538 | 9 | 1.78% |
| Tesseract, best model, default page mode, raw images | 693 | 130 | 442 | 2,202 | 21.47% |

The cleaned Tesseract rows use page mode 6, which treats the page as one block of text. The branch has the other setups. None had fewer wrong numbers than Tesseract's best row here.

On the fixtures alone, which have 2,300 values, PP-OCRv5 got 1 number wrong. The best Tesseract setup got 19 wrong.

Wrong numbers by type of image:

| Images | Values | PP-OCRv5, 1600-pixel limit, raw | Tesseract, fast model, cleaned |
|---|---|---|---|
| Clean 300 dpi | 454 | 0 | 4 |
| Clean 150 dpi | 454 | 0 | 5 |
| Skew | 1,362 | 0 | 10 |
| Noise | 1,362 | 10 | 35 |
| Faded print | 1,362 | 5 | 25 |
| Blur | 1,362 | 1 | 159 |
| JPEG damage | 1,362 | 22 | 79 |
| Uneven light | 1,362 | 0 | 26 |
| Photo at an angle | 1,362 | 14 | 67 |

### Silent mistakes

The worst mistake is a wrong value that still looks real, because no format check can notice it. Tesseract made 125 of these at its best. About half were lost decimal points, such as `3.4` read as `34`. PP-OCRv5 made 5:

| Source | Read as | Confidence |
|---|---|---|
| `10 to 15 minutes` | `0 to 5 minutes` | 0.85 |
| `3.0-6.5` | `3.0-65` | 0.99 |
| `5.2-9.0` | `52-9.0` | 0.93 |
| Flag `L` | `H` | 0.98 |
| Flag `L` | `H` | 0.98 |

Most of the other wrong PP-OCRv5 values had a letter in place of a digit, or the reverse, such as `06/0l/2024` or `I/2 tablet`. Code can reject those.

**The confidence score is not enough for either engine.** A limit that also flags 5% of the correct values would flag 48 of the 89 wrong PP-OCRv5 values, and 710 of the 1,031 wrong Tesseract values. Four of the five silent PP-OCRv5 mistakes had a confidence above 0.9.

### Reading order

Tesseract did better here. In page mode 6 on cleaned images, it kept every lab row together.

PP-OCRv5 returns separate pieces of text. On raw images, its own order kept 80% of lab rows together, but only 25% on skewed pages and 38% on photos. On cleaned images, at full size, it kept 97%.

### Speed, memory, and size

These are the best of three runs on an M1 Pro. Each run started a new process, and other programs were running.

| Engine | 300 dpi scan | 12-megapixel photo | Peak memory | Model files |
|---|---|---|---|---|
| PP-OCRv5, 1600-pixel limit, 4 threads | 1.3 s | 1.1 s | 567 MB | 12.7 MB |
| PP-OCRv5, full size, 4 threads | 2.1 s | 2.3 s | 2,206 MB | 12.7 MB |
| Tesseract, fast model, 1 thread | 0.6 s | 0.7 s | 233 MB | 4.1 MB |
| Tesseract, best model, 1 thread | 1.4 s | 1.4 s | 261 MB | 15.4 MB |

On macOS, the PP-OCRv5 test program with ONNX Runtime inside was 24 MB. The Tesseract one was 4.4 MB.

## Second test on new pages

A separate check repeated the best setup of each engine on the 138 images and got the same counts. It then used 5 new pages that nobody had tuned on: Georgia, Verdana at 6.5 points, Trebuchet in a ruled table, Arial Narrow, and Courier New. They made 115 images with 17,480 values.

| Engine and images | Wrong numbers | Missing values | Silent mistakes | Lab rows kept together |
|---|---|---|---|---|
| **PP-OCRv5, 1600-pixel limit, raw images** | **191** | **139** | **28** | **79%** |
| Tesseract, fast model, cleaned images | 1,418 | 1,336 | 399 | 89% |
| Tesseract, table lines also removed | 763 | 90 | 375 | 100% |

- **The choice holds, but the first test was too hopeful.** PP-OCRv5's wrong numbers doubled, from 0.5% to 1.1% of the values. Other Tesseract settings got at least 721 numbers wrong.
- **The font matters.** On the Georgia page, PP-OCRv5 read zeros as the letter `o` and got 103 numbers wrong. Tesseract got 32 wrong there.
- **Some silent mistakes were dangerous.** PP-OCRv5 read `1/2 tablet` as `12 tablet`, and `3.125 mg` as `3,125 mg`. Of its 28 silent mistakes, 22 had a confidence of 0.9 or more.
- **PP-OCRv5 is not better at `H` and `L` flags.** It got 33 of 1,932 wrong and missed 96. Tesseract with table lines removed got 82 wrong and missed 45.

## Shipping

| Question | PP-OCRv5 | Tesseract |
|---|---|---|
| Code license | Apache-2.0. ONNX Runtime uses MIT. | Apache-2.0. Leptonica, which it needs, uses a BSD 2-clause license. |
| Model license | Apache-2.0 | Apache-2.0 |
| Our license check | Passes, now that BSL-1.0 is on our list. | Passes |
| Rust crate | `oar-ocr` 0.12.0, released December 17, 2026. Needs Rust 1.95. | `tesseract-rs` 0.6.1, released December 3, 2026. Needs Rust 1.88. |
| Windows build | Links a ready-made ONNX Runtime library | Compiles from source with CMake and the Visual Studio compiler |

One person wrote most of each crate. Both projects run automated tests on Windows. Our CI builds `oar-ocr` there and reads the fake scans with it. We have not built `tesseract-rs` there.

With default features, both crates use a networking crate that `deny.toml` blocks to download files during the build. With those features off, neither one uses a blocked crate. Download pinned files with a script that checks them instead, as `scripts/fetch-pdfium.js` does.

### Network use

- **Tesseract.** The macOS test program contained no network functions.
- **Microsoft's ONNX Runtime 1.31.** The official macOS build sends usage data by default. With the network blocked, the test program saved one event to send. It held a device identifier, the Mac model, the macOS version, and the program name. It held no document text. [Microsoft's privacy page](https://github.com/microsoft/onnxruntime/blob/v1.31.0/docs/Privacy.md) says that the official Windows builds send data too.
- **The ONNX Runtime build from the `ort` project.** On macOS, the test program contained no network functions and saved no event. It read the same text as Microsoft's build on 23 images. The Windows file contains Windows event tracing code, but not the code that sends data directly. It has run only in CI.

## What the design needs

1. **Use an ONNX Runtime without telemetry.** Link the build from the `ort` project, or compile ONNX Runtime with `--no_telemetry`. Also set `ORT_DISABLE_TELEMETRY=1` before ONNX Runtime starts. Add a test that fails if the shipped library contains the code or the address that uploads data. Do not search for the word "telemetry", because the `ort` builds still contain unused telemetry names. Decide separately whether Windows event tracing is acceptable.
2. **Never trust confidence alone.** Show the image crop beside every value from OCR, even when the confidence is high.
3. **Reject impossible values.** Flag a date, dose, or lab value that contains a letter in place of a digit, or an unusual form such as `.88`, `28-3.2`, or `12 tablet`. Do not guess the right value.
4. **Treat `H` and `L` flags as risky.** At full size, PP-OCRv5 read `L` as `H` 23 times on raw images, all in Courier. With the 1600-pixel limit, it did so twice, and it missed 17 of the 759 flags. A missing flag has no confidence score and no image crop, so the app cannot notice it. Show the image of the whole lab row, and never treat a missing flag as "not flagged".
5. **Rebuild rows from positions.** Do not rely on the order that the engine returns.
6. **Do not clean images by default.** At full size, PP-OCRv5 made more mistakes on cleaned images. Straightening the page may still help to rebuild rows.
7. **Keep the 1600-pixel limit.** It used about a quarter of the memory and made fewer mistakes. This matters for basic mode, which has a target of 4 GB of RAM.

## The `ocr` crate

`src-tauri/crates/ocr` reads one page image with the setup above. These results come from December 24, 2026, on an M1 Pro with other programs running.

### Accuracy of the crate

| Images | Clinical values | Wrong | Missing | Wrong values with a mark | Right values with a mark | Lab rows kept together |
|---|---|---|---|---|---|---|
| The 138 images of the first test | 10,442 | 89 | 17 | 89 | 6% | 97% |
| 45 images of 5 new pages, in 5 other fonts | 5,229 | 130 | 8 | 125 | 8% | 96% |
| **78 images by a separate tester, in 5 more fonts** | **9,659** | **149** | **39** | **30** | **11%** | **99%** |

- **The marks can miss most mistakes on new fonts.** Trust the last row most. When the rules for the marks were written, nobody had seen those pages, and the rules caught 30 of 149 wrong values there. The rules came from the mistakes of the first test, and the second row used similar pages. On a later set of 10 other fonts, the current rules caught 23 of 26 wrong values.
- We then added rules for strange symbols such as `θ.122`, misread units such as `mg/dI`, and lost degree signs. With them, 118 of the tester's 149 wrong values have a mark. Of the other 31, 29 only have an extra comma, period, or semicolon after the right value. **This does not show how the rules do on other fonts**, because we wrote them after seeing these mistakes.
- Spaces in a date, such as `04 / 26 / 2025`, no longer cause a mark. On the tester's two discharge pages, the share of right values with a mark fell from 40% and 26% to 9% and 5%. On all of the tester's pages, it is now 9%.
- "Right values with a mark" leaves out `H` and `L` flags, because every flag gets a mark.
- **A missing value usually has no mark**, because there is no text to mark. Most of the missing values were flags.
- The crate kept all lab rows together on pages tilted by up to 6 degrees. **On photos taken at a strong angle, it mixed up many rows.** It kept 30 of 70 at the strongest angle in the first test, and 58 of 90 at a medium angle on the new pages.

### Size, speed, and memory

On macOS, the app would grow by about 45 MB: from 12.6 MB to 44.5 MB for the program, and 12.7 MB for the models.

| Image | Time | Peak memory |
|---|---|---|
| 300 dpi scan | 1.0 s | 602 MB |
| 150 dpi scan | 1.3 s | 460 MB |
| 12-megapixel photo | 1.3 s | 582 MB |

Loading the models takes 0.1 seconds more. This is with 4 threads. The tester saw higher numbers: memory reached 1.32 GB over many pages, and a 25-megapixel page of small print took 16.5 seconds and 1.21 GB.

**Unloading the engine does not make the app smaller on macOS.** After the engine was dropped, only 14 MB was still in use, but macOS kept counting about 440 MB for the process, also 20 seconds later. The process can use that memory again: 300 MB of new data did not make it grow. Turning off ONNX Runtime's memory pool did not help. To give the memory back before the language model loads, run the engine in a worker process and end it. Nobody has measured this on Windows.

### Files

`scripts/fetch-ocr.py` checks each download before it installs the file, and checks every installed file on each run. None of them is in the repository.

| File | Source | License |
|---|---|---|
| `find-text.onnx` (4.8 MB) | PP-OCRv5 mobile text finder from PaddleOCR, converted by the `oar-ocr` project | Apache-2.0 |
| `read-text.onnx` (7.9 MB) | PP-OCRv5 English mobile reader from PaddleOCR, converted by the `oar-ocr` project | Apache-2.0 |
| `characters.txt` (1 KB) | The characters that the reader knows, from PaddleOCR | Apache-2.0 |
| `libonnxruntime.a` or `onnxruntime.lib` | ONNX Runtime 1.31.0, built by the `ort` project | MIT. It contains other open-source libraries, which its `ThirdPartyNotices.txt` lists. |

The Windows archive also holds Microsoft's `DirectML.dll`, which is not open source. The script leaves it out. ONNX Runtime refers to that library, but Windows only loads it if a program asks for the GPU, and this app does not.

### Proof that nothing is sent

`scripts/check-no-upload.js` searches a library or program for the code that uploads usage data. CI runs it on macOS and Windows.

| File | macOS | Windows |
|---|---|---|
| Microsoft's official ONNX Runtime 1.31.0 | Fails. It contains the upload library and its address. | Fails. It contains the ID that tells Windows to upload its events. |
| The build from the `ort` project | Passes | Passes |

- **On Windows, an address search is not enough.** Microsoft's file has no upload address. It marks its events with a group ID, and a Windows service uploads them. The `ort` build does not have that ID.
- The `ort` build for Windows can still write events that a tool on the same computer can record. The crate asks ONNX Runtime to turn them off, but a recording tool that starts later can turn them on again. They stay on the computer unless such a tool sends them.
- On macOS, the test program has no network functions. It also reads a page with the network and all file writing blocked.

## Limits

- The crate ran on Windows only in CI, on the fake scans of the fixtures.
- **Text in two columns joins across the page.** The tester got `Digoxin 88 mcg ... STOP taking Montelukast` as one line. This is dangerous, because an instruction can seem to belong to another medicine. The crate now marks the second piece with `may_be_apart`, and whoever connects it to the app must not read the two pieces together. The lines still go from top to bottom across both columns. The position cannot tell two columns from a table of medicines, and a wrong guess would take a medicine away from its instruction. So some tables of medicines, some lab tables with a long result, and some forms get the mark too. A row without a mark is not proof that its pieces belong together. The crate misses the columns if no row of a page has three words on both sides of the gap, and two of the three must have letters. It also misses short rows whose right side is centered or far indented, and rows where the gap is narrower than the text is high.
- **Sideways pages give readable nonsense with few marks.** The crate does not notice that a page is sideways.
- **Missing flags have no mark.** They were 35 of the tester's 39 missing values.
- The marks miss misspelled words, such as `at bedrime`, and mistakes that look like another real value.
- A program made the images. Nobody has tested a real scanner, a phone camera, a crumpled page, or a printed form.
- The two tests had only 11 pages, and used the same kinds of image damage. The same values repeat across images, so the counts are not independent.
- The 1600-pixel limit was chosen on the images of the first test. The second test did not compare it with full size.
- Nobody has tested Windows outside CI, a computer with 4 GB or 8 GB of RAM, a GPU, handwriting, or print smaller than 6.5 points.
- The larger PP-OCRv5 server models, the newer PP-OCRv6, and Apple Vision were not tested.
- The accuracy test used Microsoft's ONNX Runtime with telemetry turned off and the network blocked, not the build that the app should ship.
- Two early test runs had network access, before we found the telemetry. They may have sent Microsoft events like the one above. All text in them was invented.
