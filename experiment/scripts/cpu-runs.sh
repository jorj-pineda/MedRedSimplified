#!/bin/bash
# Ten segments on the processor only, for each model, one at a time.
cd "$(dirname "$0")/.."; M=${MEDRED_MODELS:?Set this to the folder with the model files}; T=test/cpu-10.txt; O=results/cpu; mkdir -p $O
scripts/run.sh $M/Qwen3.5-4B-Q4_K_M.gguf prompts/a.txt $T $O/qwen-q4-a.jsonl --cpu
scripts/run.sh $M/Qwen3.5-4B-Q4_K_M.gguf prompts/b.txt $T $O/qwen-q4-b.jsonl --cpu
scripts/run.sh $M/exp2/gemma-4-E4B_q4_0-it.gguf prompts/b.txt $T $O/gemma-b.jsonl --cpu
scripts/run.sh $M/exp2/Qwen3.5-4B-Q8_0.gguf prompts/b.txt $T $O/qwen-q8-b.jsonl --cpu
echo all processor runs done
