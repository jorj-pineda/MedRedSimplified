# Translation results

This experiment tested whether a small local model can translate discharge papers into plain Spanish. It can, but only when code protects the doses and rewords risky phrases first.

The scripts and full output are on the [`experiment/translation`](https://github.com/jorj-pineda/MedRedSimplified/tree/experiment/translation/experiment) branch. All text was invented.

## Decision

Use **Qwen3.5 4B** as the default model, and keep **Gemma 4 E4B** as the backup. Jorge reviewed sample Spanish from both.

Keep the model replaceable. No code outside the inference module may depend on one model.

## Method

- Each model translated 32 segments: 22 from the synthetic discharge summary and 10 invented sentences that are easy to get wrong.
- Each segment ran twice. The raw run gave the model the original text. The locked run replaced doses, dates, frequencies, and drug names with placeholders, and code put them back.
- A second test used 14 segments. Code first reworded risky phrases in plain English, such as "Hold warfarin" to "Do not take warfarin".
- All models ran through `llama.cpp` on an M1 Pro with its GPU, with temperature 0.

## Results

| Model | File size | Time for 64 requests | Result |
|---|---|---|---|
| Qwen3.5 4B, Q4_K_M | 2.7 GB | 68 s | Good Spanish, sometimes stiff. No added symptoms. |
| Gemma 4 E4B, Q4_0 | 5.2 GB | 54 s | The most natural Spanish. It turned "chest pain" into "strong chest pain" in the list of reasons to call 911. |
| Hy-MT3 1.8B, Q8_0 | 1.9 GB | 35 s | Weak. It used the word for a treasure chest in "chest X-ray". |
| Ministral 3 3B, Q4_K_M | 2.2 GB | 140 s | Unsafe. It invented doses, a diagnosis, and long advice. |

All four models use the Apache-2.0 license.

## What the design needs

1. **Lock doses and frequencies.** From the raw text, Hy-MT3 translated `TID` (three times a day) as "every 2 days". All four models rewrote the date `03/16/2026`, either with the day first or in words. The locked runs of Qwen, Gemma, and Hy-MT3 kept these values.
2. **Reword risky phrases by code.** With the drug name locked, Qwen, Gemma, and Hy-MT3 translated "Hold warfarin" as "Keep warfarin". No automatic check noticed. With the phrase list, Qwen and Gemma told the patient not to take the medicine in all four "hold" sentences about medicines, and left "Hold pressure on the site" alone.
3. **Reject long output.** Ministral often answered one line with a page of advice. A limit on length compared with the source would catch this.
4. **Expect mistakes that no check finds.** Qwen changed "the morning of surgery" to "the day of surgery". The original must stay beside the translation.

## Limits

- The test is small, and one person reviewed only some of the Spanish.
- Nobody has tested an 8 GB computer, a computer without a GPU, Windows, or plain English output.
- The memory use of the models was not measured in a comparable way.
- The phrase list was written after seeing some of these mistakes, so new documents will contain phrases that it misses.

## Rules on Chinese technology

Checked on December 23, 2026. This is not legal advice.

Alibaba makes Qwen. [Texas lists Alibaba](https://dir.texas.gov/information-security/covered-applications-and-prohibited-technologies) and its affiliates as prohibited on state-owned devices and networks. The list is for state agencies and their staff. It does not mention private use or publishing open-source software. It does not say whether it covers a downloaded model that runs offline.

A Texas agency, a public university, or a state-run hospital may therefore be unable to use the app with Qwen. For those users, Gemma comes from Google, which is not on the list.

The same list includes Baidu, which makes PP-OCRv5, and Tencent, which makes Hy-MT3.
