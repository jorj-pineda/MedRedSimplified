# OCR experiment

The scripts behind `docs/ocr.md`. All text is invented. This is a prototype, not app code.

You need an Apple Silicon Mac, Rust 1.95 or later, CMake, [uv](https://docs.astral.sh/uv/), and about 3 GB of free disk space. Nothing is installed globally. Use a folder outside the repository for the downloads and images:

```bash
work=/tmp/ocr-experiment
experiment/get.sh $work/data                                       # Download and check the sources, runtime, and models
experiment/build.sh $work/data                                     # Build both programs
uv run experiment/make-images.py $work/raw                         # 138 fake scans and photos from a fixed seed
uv run experiment/clean-images.py $work/raw $work/clean            # The same images after cleanup
experiment/run.sh $work/data $work/raw $work/out-raw paddle-mobile paddle-mobile-1600 tess-best-3 tess-best-6 tess-fast-3
experiment/run.sh $work/data $work/clean $work/out-clean paddle-mobile tess-best-3 tess-best-6 tess-fast-6
uv run experiment/score.py $work/raw $work/out-raw --errors paddle-mobile paddle-mobile-1600 tess-best-3 tess-best-6 tess-fast-3
uv run experiment/score.py $work/clean $work/out-clean --errors paddle-mobile tess-best-3 tess-best-6 tess-fast-6
experiment/bench.sh $work/data $work/raw/discharge-summary-1_clean_300_dpi_1.png  # Time and memory
```

- `paddle-mobile` is the PP-OCRv5 mobile text finder with the English mobile reader. `paddle-mobile-1600` finds text on a smaller copy of the page.
- `tess-best-6` is Tesseract with the `tessdata_best` model and page mode 6 (one block of text). Mode 3 is the default, which looks for columns.

**Microsoft's ONNX Runtime sends telemetry by default.** `run.sh` and `bench.sh` set `ORT_DISABLE_TELEMETRY=1`, and `run.sh` also blocks the network. Do not start the `paddle` program without that variable.

`results/` holds the full output of both engines (`raw/`, `clean/`), the scores (`scores-*.txt`), the speed test, and the license check.

`get.sh` uses Tesseract 5.5.5 and Leptonica 1.87.0, which are the versions that `tesseract-rs` 0.6.1 supports.

The files in `results/raw` and `results/clean` are compressed. Run `gunzip -r` on a copy before you score them. `score.py` also needs `truth.json` and `images.json` from `make-images.py` or `clean-images.py`.
