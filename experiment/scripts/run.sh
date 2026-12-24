#!/bin/bash
# run.sh <model.gguf> <prompt.txt> <segments.txt> <out.jsonl> [--cpu] [--seed N]
# Runs one setup alone and saves the time and memory report from macOS beside the output.
cd "$(dirname "$0")/.."
/usr/bin/time -l harness/target/release/harness translate "$@" 2> "${4%.jsonl}.time"
