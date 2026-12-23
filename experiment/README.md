# Translation experiment

The scripts behind `docs/translation.md`. All text is invented. This is a prototype, not app code.

You need `llama-server` from llama.cpp (build 9550 was used), Python 3, and up to 6 GB of free disk space.

```bash
cd experiment
./get.sh unsloth/Qwen3.5-4B-GGUF Qwen3.5-4B-Q4_K_M.gguf             # Download and check one model
python3 run.py qwen3.5-4b models/Qwen3.5-4B-Q4_K_M.gguf             # 32 segments, raw and locked
python3 phrases.py qwen3.5-4b models/Qwen3.5-4B-Q4_K_M.gguf         # 14 segments, with and without the phrase list
```

`results/` holds the full output of `run.py` for each model.
