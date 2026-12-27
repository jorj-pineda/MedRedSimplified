# Translation results

Three tests asked whether a small local model can translate discharge papers into plain Spanish. It can, but only when code protects the doses and rewords risky phrases first.

All text in the tests was invented.

## Decision

Use **Gemma 4 E4B** as the default model, and keep **Qwen3.5 4B** as the backup. Jorge approved the switch on December 24, 2026, after [a second, blind test](#second-test) found Gemma clearly better. Qwen was the first choice, from the first test.

**The translations are not good enough to release yet.** In [the latest blind test](#third-test), 2 of 89 accepted Gemma translations were wrong and none was harmful. That is close to the bar, but the test is too small to show that harmful ones are rare. The release bar is in [roadmap.md](../roadmap.md#phase-6-evaluation-on-synthetic-data): on new text, no harmful translation and at most 1 in 50 wrong.

Keep the model replaceable. The file, chat marks, prompt, and word list are in one place, in `model.rs`, `prompt.txt`, and `words.tsv` in the `rewriting` crate.

## Second test

The scripts, prompts, output, and the judge's verdicts are on the [`experiment/translation-2`](https://github.com/jorj-pineda/MedRedSimplified/tree/experiment/translation-2/experiment) branch.

Each setup translated the same 100 invented segments through the app's real value locking and checks. An AI judge (Claude Opus) then rated every accepted translation without knowing which setup wrote it.

| Setup                            | Accepted | OK     | Minor  | Wrong | Harmful |
| -------------------------------- | -------- | ------ | ------ | ----- | ------- |
| Qwen3.5 4B Q4_K_M, first prompt  | 74       | 38     | 26     | 6     | 4       |
| Qwen3.5 4B Q4_K_M, new prompt    | 83       | 48     | 25     | 6     | 4       |
| Qwen3.5 4B Q8_0, new prompt      | 83       | 54     | 20     | 5     | 4       |
| **Gemma 4 E4B Q4_0, new prompt** | **84**   | **69** | **10** | **3** | **2**   |

The app shows the original for a segment that is not accepted.

Gemma's two harmful translations hid a warning. "Lock up all guns and medicines" became "put away", and "soak through a pad" became "wet a diaper". Its three wrong ones were about hugging a pillow, swimming, and packing a wound. Code now rewords the lock, pad, and wound phrases before the model sees them, but only in the exact forms in the glossary. It rewords the pad phrase only when the text mentions bleeding, a period, or birth. Otherwise the app shows the original.

### The model file

|                   |                                                                                                      |
| ----------------- | ---------------------------------------------------------------------------------------------------- |
| File              | `gemma-4-E4B_q4_0-it.gguf` from [Google](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf) |
| Size and download | 5,154,941,280 bytes (5.2 GB). Qwen's file is 2.7 GB.                                                 |
| SHA-256           | `676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee`                                   |
| License           | Apache-2.0                                                                                           |

### Speed and memory

Measured on one M1 Pro Mac with 16 GB of RAM. The time is the average for one segment, with a second try when the first one fails. The processor runs used 10 of the segments.

|                                 | Time, GPU | Time, processor only | Most memory in use, GPU | Most memory in use, processor only |
| ------------------------------- | --------- | -------------------- | ----------------------- | ---------------------------------- |
| Gemma 4 E4B Q4_0                | 2.5 s     | 6.3 s                | 5.2 GB                  | 7.6 GB                             |
| Qwen3.5 4B Q4_K_M, first prompt | 1.8 s     | 3.8 s                | 3.1 GB                  | 5.8 GB                             |

These memory figures include the model file, which macOS maps into memory and can drop and read again when another program needs the space. Without mapped files, macOS counted 0.3 GB for Gemma with the GPU and 3.2 GB with the processor only. The true need is between the two figures. **Nobody has tested a real 8 GB computer.** Gemma may be slow there or may not fit.

### Stopping without a GPU

Measured once on December 27, 2026, on the same M1 Pro Mac, with the real app program in its sandbox and a temporary change that turned the GPU off. Stopping during loading ends the process, which took at most 0.04 seconds. During a translation, the model notices a stop only between two steps, and its first step reads the whole text:

| Text          | Time until it stopped |
| ------------- | --------------------- |
| 72 letters    | 0.2 s                 |
| 288 letters   | 0.8 s                 |
| 720 letters   | 2.0 s                 |
| 2,520 letters | 6.4 s                 |

The next page waits this long for its translation. A slower computer needs more time, and after 30 seconds the app ends the process. Nobody has measured this on Windows.

### Check of the app's own code

This check used the prompt from the second test. The app now uses [the current setup](#current-setup).

The app's code then translated 25 of 32 lines of the synthetic discharge summary, 27 of 28 lines of the lab report, and 71 of 81 other invented sentences. The rest stay in English. The agent that made the change read the Spanish. Two problems led to new checks:

- For "Synthetic test document. The patient and all details are invented.", Gemma answered in English: "Please provide the English text you would like me to translate." The app now refuses most answers in English and common remarks about the task. A short English answer can still pass. These two checks refused none of 678 different answers that the earlier checks had accepted, after one more good answer in this run led to a longer word list.
- It left "CONTINUE" out of three medicine lines. The app now refuses an answer with fewer words for "continue" than the original, so those lines stay in English.

No check catches these problems:

- It left "Example" out of the names "Example Valley Hospital" and "Example Valley Laboratory".
- It left "Flag" out of the lab table header.
- It wrote "gas" for "gauze" in wound packing. Code now writes "gauze cloth" there. That fixed two of three test sentences, but "Do not pack the wound with dry gauze" still became "gas estéril seco" (dry sterile gas).

### Limits of the second test

These limits are about the table above, not the current setup.

- It is one test, with one AI judge, on one Mac, with invented text. No person has checked the judge's verdicts.
- With 84 accepted translations, the counts of wrong and harmful ones are small and could differ on new text.
- The three rewordings were written after seeing these mistakes, so this test cannot show how much they help.

## Current setup

Another LLM agent (Gemini) wrote this setup after the second test. The numbers in the second test do not describe it. [The third test](#third-test) compared it with the setup before it.

- The prompt has more rules. Its six examples go to Gemma as earlier turns of the conversation.
- The second try uses `top_k` 64, `top_p` 0.95, and temperature 0.5, with a fixed seed. The first try always takes the most likely word.
- A list goes to Gemma with one line for each item, as in that agent's tests.
- `words.tsv` has Spanish for 28 difficult words. Gemma sees only the ones in the segment. **Jorge has not approved the Spanish yet.**

That agent wrote 60 new segments and did not change them while it worked. The checks accepted 44 with the old setup and 44 with the new one. Its own reading found improvements and new mistakes, such as "No se sude la nariz" (do not sweat your nose) for "Do not blow your nose".

The app's code gave these results with the current setup, on one M1 Pro Mac:

| Text              | Accepted, old setup | Accepted, current setup | Time for one segment, GPU |
| ----------------- | ------------------- | ----------------------- | ------------------------- |
| Discharge summary | 25 of 32            | 30 of 32                | 2.2 s                     |
| Lab report        | 27 of 28            | 28 of 28                | 1.9 s                     |
| Other sentences   | 71 of 81            | 77 of 81                | 2.2 s                     |

An accepted translation can still be wrong. New mistakes in these files include "no se bañé" (a wrong verb form) for "do not soak", "durante 1 semanas", and an inhaler to use "con sibilancias" (with wheezing) instead of for wheezing.

Ten other segments took 10.8 s each with the processor only, and 8 were accepted.

**The app now reads the instructions once.** They are about 610 tokens, and the model read them again before each segment. That took 1.7 of about 2.1 seconds. Now the app keeps what the model knows after them, and each segment starts from there in a new context. The Spanish of 85 other lines, with lists and long passages, stayed the same word for word. On an M1 Pro:

| Test                                       | Before  | After  |
| ------------------------------------------ | ------- | ------ |
| 32 lines of the discharge summary          | 75.9 s  | 19.4 s |
| 85 other lines                             | 205.0 s | 56.7 s |
| 5 lines, with the processor only           | 52.1 s  | 9.6 s  |
| Loading the model                          | 4.9 s   | 6.7 s  |
| Loading the model, with the processor only | 6.1 s   | 13.2 s |

### How much of a document is in Spanish

Most text of a real layout never reaches the model. This test counts the lines that the app shows in Spanish, in the test summary and in five [development documents](../tests/development/README.md). It ran on December 27, 2026 with the app's own code, on an M1 Pro.

| Document            | Lines in Spanish before | With lists in one piece | All lines |
| ------------------- | ----------------------- | ----------------------- | --------- |
| `discharge-summary` | 22                      | 22                      | 32        |
| `going-home-form`   | 0                       | 0                       | 39        |
| `mixed-pages`       | 4                       | 4                       | 17        |
| `summary-columns`   | 2                       | 2                       | 50        |
| `summary-prose`     | 6                       | 12                      | 56        |
| `summary-table`     | 4                       | 4                       | 59        |

A list below "Do not:" or "Call 911 if you have:" now goes to the model in one piece with that line. The checks compare each item on its own, so a "not" cannot move to another item. Only a list about calling 911 can ignore the text above it, and only at the start of a new part in larger text. "Go to the emergency room if you have:" can depend on a condition far above, so it cannot. The list with reasons to call 911 in `summary-prose` is now in Spanish. The one in `summary-table` is not, because its first line has the size of the normal text. So the app cannot be sure that a line above it, such as "If you cannot reach your surgeon:", does not belong to it. A list about medicines always stays in English.

The main reasons for the rest:

- One line that the app is not sure about counts as the introduction of everything below it, often up to the end of the document. A paragraph that ends with "164 lb." is one example, because "lb." can also be in the middle of a sentence.
- Tables, columns and forms have wide spaces, where the order of the words is not clear.
- Medicine lines stay unless they start with their own status.

These documents were known while the rules were written, so new documents can do worse.

## Third test

This blind test compared Gemma with the old and the current setup. One LLM agent wrote 100 sentences and 20 bullet lists without seeing the prompt, and did not change them after it saw an answer. A second agent graded every accepted translation without knowing which setup wrote it. Both agents were Claude Opus 5.6.

| Text      | Setup   | Accepted  | OK  | Minor | Wrong | Harmful |
| --------- | ------- | --------- | --- | ----- | ----- | ------- |
| Sentences | Old     | 74 of 100 | 52  | 20    | 1     | 1       |
| Sentences | Current | 74 of 100 | 53  | 19    | 2     | 0       |
| Lists     | Old     | 7 of 20   | 4   | 3     | 0     | 0       |
| Lists     | Current | 15 of 20  | 10  | 5     | 0     | 0       |

**The current setup stays.** It handles lists much better, partly because the model now gets one line for each item. For sentences, the two are about equal. 52 of the translations were the same.

- **Harmful, old setup:** numbing medicine that "should wear off" became "debería hacer efecto" (should take effect).
- **Wrong, both setups:** "cannot catch your breath" became "no puede respirar" (cannot breathe).
- **Wrong, current setup:** `mIU/L` became `UI/L`, which is 1,000 times larger. Code does not lock this unit yet. It must, because values and units may never change.

The counts of wrong and harmful translations are too small to compare the setups. No person has checked the grades.

## First test

### Method

The scripts and full output are on the [`experiment/translation`](https://github.com/jorj-pineda/MedRedSimplified/tree/experiment/translation/experiment) branch.

- Each model translated 32 segments: 22 from the synthetic discharge summary and 10 invented sentences that are easy to get wrong.
- Each segment ran twice. The raw run gave the model the original text. The locked run replaced doses, dates, frequencies, and drug names with placeholders, and code put them back.
- A second test used 14 segments. Code first reworded risky phrases in plain English, such as "Hold warfarin" to "Do not take warfarin".
- All models ran through `llama.cpp` on an M1 Pro with its GPU, with temperature 0.

### Results

| Model                  | File size | Time for 64 requests | Result                                                                                                        |
| ---------------------- | --------- | -------------------- | ------------------------------------------------------------------------------------------------------------- |
| Qwen3.5 4B, Q4_K_M     | 2.7 GB    | 68 s                 | Good Spanish, sometimes stiff. No added symptoms.                                                             |
| Gemma 4 E4B, Q4_0      | 5.2 GB    | 54 s                 | The most natural Spanish. It turned "chest pain" into "strong chest pain" in the list of reasons to call 911. |
| Hy-MT3 1.8B, Q8_0      | 1.9 GB    | 35 s                 | Weak. It used the word for a treasure chest in "chest X-ray".                                                 |
| Ministral 3 3B, Q4_K_M | 2.2 GB    | 140 s                | Unsafe. It invented doses, a diagnosis, and long advice.                                                      |

All four models use the Apache-2.0 license.

### What the design needs

1. **Lock doses and frequencies.** From the raw text, Hy-MT3 translated `TID` (three times a day) as "every 2 days". All four models rewrote the date `03/16/2026`, either with the day first or in words. The locked runs of Qwen, Gemma, and Hy-MT3 kept these values.
2. **Reword risky phrases by code.** With the drug name locked, Qwen, Gemma, and Hy-MT3 translated "Hold warfarin" as "Keep warfarin". No automatic check noticed. With the phrase list, Qwen and Gemma told the patient not to take the medicine in all four "hold" sentences about medicines, and left "Hold pressure on the site" alone.
3. **Reject long output.** Ministral often answered one line with a page of advice. A limit on length compared with the source would catch this.
4. **Expect mistakes that no check finds.** Qwen changed "the morning of surgery" to "the day of surgery". The original must stay beside the translation.

### Limits of the first test

- The test is small, and one person reviewed only some of the Spanish.
- Nobody has tested an 8 GB computer, a computer without a GPU, Windows, or plain English output.
- The memory use of the models was not measured in a comparable way.
- The phrase list was written after seeing some of these mistakes, so new documents will contain phrases that it misses.

## Rules on Chinese technology

Checked on December 24, 2026. This is not legal advice.

Alibaba makes Qwen. [Texas lists Alibaba](https://dir.texas.gov/information-security/covered-applications-and-prohibited-technologies) and its affiliates as prohibited on state-owned devices and networks. The list is for state agencies and their staff. It does not mention private use or publishing open-source software. It does not say whether it covers a downloaded model that runs offline.

The default model, Gemma, comes from Google, which is not on the list. A Texas agency, a public university, or a state-run hospital may be unable to use the app with the backup, Qwen.

The same list includes Baidu, which makes PP-OCRv5, and Tencent, which makes Hy-MT3.
