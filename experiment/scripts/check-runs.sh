#!/bin/bash
# The self-check: the same model answers yes or no about its own accepted translations.
cd "$(dirname "$0")/.."; M=${MEDRED_MODELS:?Set this to the folder with the model files}; O=results/check; H=harness/target/release/harness
Q4=$M/Qwen3.5-4B-Q4_K_M.gguf; Q8=$M/exp2/Qwen3.5-4B-Q8_0.gguf; G=$M/exp2/gemma-4-E4B_q4_0-it.gguf
for s in a b c d; do python3 scripts/check.py pairs results/test/$s.jsonl $O/$s.pairs; done
cat $O/known.pairs $O/labelled.pairs > $O/all-labelled.pairs
$H check $Q4 prompts/check.txt $O/b.pairs $O/b.jsonl
$H check $G  prompts/check.txt $O/c.pairs $O/c.jsonl
$H check $Q8 prompts/check.txt $O/d.pairs $O/d.jsonl
$H check $Q4 prompts/check.txt $O/a.pairs $O/a.jsonl
$H check $Q4 prompts/check.txt $O/all-labelled.pairs $O/labelled-qwen-q4.jsonl
$H check $G  prompts/check.txt $O/all-labelled.pairs $O/labelled-gemma.jsonl
echo all checks done
