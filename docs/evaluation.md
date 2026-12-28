# How to evaluate v0.1

**Status: no release candidate has passed this protocol.** Use it with the [roadmap](../roadmap.md) and [safety rules](../AGENTS.md#safety-rules-for-health-content). The thresholds below are project release criteria for a finite test set. They do not establish a population error rate or clinical safety.

## Prepare now

1. Use only invented content. Generate shared [fixtures](../tests/fixtures/README.md) with [the generator](../scripts/make-fixtures.py). Use development cases for experiments. Keep all previously inspected failures as regression cases.
2. Have an independent evaluator prepare a sealed set of 10 to 20 new whole documents. Keep its inputs and answers outside the development checkout until the candidate is frozen. Include different settings, layouts, fonts, medication changes, urgent lists, tables, forms, fractions, date ambiguity, bad text layers and hidden instructions.
3. Label source pages, regions, values, relationships, expected actions, urgency, warnings and intentionally unreadable regions before running the app. Include both supported documents and rejection cases. Set minimum useful coverage for each language and document type with Jorge before opening the set. Record those targets below. An unset target blocks approval.
4. Run development documents through the actual reader after changes to extraction, segmentation, locking, models or presentation. Review the rendered page and what the reader sees. A standalone model run cannot qualify the app. The [baseline](development-baseline.md) has the command for the invented [development documents](../tests/development/README.md), and the problems that the reader has with them today. It is not evidence for a release.

## Run the sealed evaluation

Freeze the commit, installers, model checksum, prompt, glossary, segmentation rules, validators and enabled options. Record them with the OS, hardware and test set identifier. Run each shipping combination on both platforms. Score English and Spanish separately. Count each unique source segment once per configuration, including retries as one outcome.

Have a bilingual reviewer compare the output with the original pages. Jorge reviews the Spanish glossary, warnings, disclaimer and sample rewrites. Obtain a second review of dosing phrases and warnings from someone with medical experience. Record disagreements and resolve them before approval. Automated judgments can help triage cases. They cannot sign off.

After inspection, move exposed cases into regression coverage. If the candidate changes, rerun regressions and use fresh unseen documents for the affected evaluation. Record failures alongside successes.

## Required results

| Check | How to score | Pass condition |
|---|---|---|
| Source fidelity | Check every displayed clinical value against the rendered original, including unit, drug, row, flag and context. Count omissions separately. | 100% exact values and correct associations. No silent omissions or unmarked unreliable regions. |
| Meaning | Count wrong and harmful rewrites among displayed rewrites. Review medication status, negation, conditions, dates, urgency and added or missing actions. | Zero harmful results, zero incorrect medication or warning segments, and no added, reversed or dropped instructions. At most 2% of displayed rewrites have other meaning errors. |
| Coverage | Divide correct rewrites by all eligible source segments, including skipped and fallback text in the denominator. Report warnings separately. | Meet the predeclared targets. No silently skipped pages, instructions or warnings. Flag untranslated warnings prominently in the selected language. |
| Fallback | Count segments left in the original by reason, including those never sent for inference. Inspect basic mode and fallback text. | Keep the original, explain frequencies through the reviewed glossary, flag uncertain date order and show the disclaimer. No unexplained English frequencies in Spanish. |
| Readability | Assess rewritten prose separately from verbatim values. Record the formula and human review. | English at or below grade 8. Use a Spanish readability formula and reviewer approval for Spanish. |

v0.1 has no Spanish and no rewrites, so the Spanish checks wait, and the checks of meaning, coverage and readability apply only to its explanations. For full mode, review at least 150 distinct accepted rewrites per language. This project minimum prevents a handful of successful examples from qualifying a language. Expand the sealed set with fresh cases if needed. A small sample or a high fallback rate cannot establish readiness. Report the number of documents with any error alongside segment counts.

## Optional features

- **Scans.** Compare every expected value and printed flag with the page image. Require zero unflagged wrong or missing values, flags or row associations. Withhold uncertain results and verify every required crop. Count false alarms separately.
- **Checklist.** On new summaries, require at least 90% of displayed items to be correct and at least 90% of expected actions to be correctly captured. Match each action once. Count duplicates, unclear items, missing actions, wrong categories and lost urgency. Require zero dangerous results and a source link for every item.
- **Combinations.** Repeat these checks on scanned inputs used for rewriting or checklists, including mixed PDFs. If the combination fails, disable it. Show which pages were excluded.

## Release record

Add one dated entry per candidate. Link only synthetic evidence.

| Evidence | Status |
|---|---|
| Frozen build, configurations, coverage targets and set identifier | Pending |
| Counts, denominators, document-level failures and human review by language | Pending |
| Optional paths tested, disabled and combined | Pending |
| Offline, network, residue and hardware results on macOS and Windows | Pending |
| Outstanding failures, reviewer decisions and Jorge's release decision | Pending |
