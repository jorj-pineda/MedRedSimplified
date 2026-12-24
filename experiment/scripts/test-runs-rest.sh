#!/bin/bash
# The Mac slept during run D, so D started again from the first segment. A, B, and C had finished.
cd "$(dirname "$0")/.."; M=${MEDRED_MODELS:?Set this to the folder with the model files}; T=test/segments.txt; O=results/test
Q4=$M/Qwen3.5-4B-Q4_K_M.gguf; Q8=$M/exp2/Qwen3.5-4B-Q8_0.gguf; G=$M/exp2/gemma-4-E4B_q4_0-it.gguf
shasum -a 256 -c <(sed 's# segments# test/segments#' test/segments.sha256) || exit 1
scripts/run.sh $Q8 prompts/b.txt $T $O/d.jsonl
scripts/run.sh $Q4 prompts/b.txt $T $O/b-seed2.jsonl --seed 2
scripts/run.sh $G  prompts/b.txt $T $O/c-seed2.jsonl --seed 2
scripts/cpu-runs.sh
scripts/check-runs.sh
echo everything done
