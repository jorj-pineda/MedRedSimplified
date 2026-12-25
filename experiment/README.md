# Translation experiment 2

A prototype, not app code. All text is invented. It compares four local setups for English to Spanish through the real `lock` and `verify`.

| Setup | File | Prompt |
|---|---|---|
| A | `Qwen3.5-4B-Q4_K_M.gguf` (unsloth) | `prompts/a.txt`, the app's prompt |
| B | the same file | `prompts/b.txt`, the new prompt |
| C | `gemma-4-E4B_q4_0-it.gguf` (google) | `prompts/b.txt` |
| D | `Qwen3.5-4B-Q8_0.gguf` (unsloth) | `prompts/b.txt` |

All files use Apache-2.0.

| File | Bytes | SHA-256 |
|---|---|---|
| Qwen Q4_K_M | 2,740,937,888 | `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4` |
| Qwen Q8_0 | 4,482,403,488 | `10cc391b403021dd11c614679d2fd92f611c3681d29e29651b717316965d61e1` |
| Gemma Q4_0 | 5,154,941,280 | `676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee` |

## Files

- `blind.tsv` is for the judge. The judge must not open `key/`, `side-by-side.md`, or `results/`.
- `verdicts.tsv` has the judge's label for each ID, and the reason when it is not `ok`. The judge was a Claude Opus agent.
- `key/key.tsv` maps an ID to its setups. `key/self-check.tsv` maps an ID to the model's own yes or no.
- `test/segments.txt` is the frozen test set. `dev/segments.txt` is the development set.
- `results/` has every raw answer, including refused ones. `scripts/stats.py` prints the counts.

## Method

- The harness copies the two tries from the `rewriting` crate: greedy first, then temperature 0.5 with a seed.
- `lock` joins lines, so a warning list went through it as one line with " • " before each item. The model saw one line per item. Its lines were joined again before `verify`.
- Five lines of the first draft of the test set were refused by `lock`. They were reworded before any prompt was tuned.
- The Mac slept during the first run of D. That partial run was thrown away, and D ran again in full.

## Run it

Set `MEDRED_MODELS` to the folder with the model files. The two files from this test go in its `exp2` folder.

```bash
export MEDRED_MODELS=/path/to/models
cd harness && cargo build --release && cd ..
scripts/test-runs.sh b   # Then cpu-runs.sh, check-runs.sh, build.py, and stats.py
```
