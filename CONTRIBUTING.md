# Contributing

Thank you for helping. MedRed Simplified shows medical papers, so a small mistake can hurt someone. Please read these rules first.

## Never share a real document

Do not put a real medical document, or a screenshot, log or text from one, in an issue, a pull request or a commit. This also applies to your own papers, and to papers with the name removed. Invent the names, dates and medical content.

## Report a problem

- **The app shows something wrong or leaves something out:** Open an issue. Say what the paper showed and what the app showed, with invented values in the same layout.
- **A security or privacy problem:** Follow [SECURITY.md](SECURITY.md). Do not open an issue.

## Change the code

1. Check the [roadmap](roadmap.md). For a new feature, or a change to the languages, the hardware or a safety rule, open an issue before you write code.
2. Follow [Building and testing](AGENTS.md#building-and-testing) to set up your computer.
3. Follow the [safety rules](AGENTS.md#safety-rules-for-health-content), the [privacy rules](AGENTS.md#privacy-rules-for-development) and the [code style](AGENTS.md#code-style-and-pull-requests). `AGENTS.md` is for people too.
4. Add a test for new behavior. For health content, test that every value stays exactly as written.
5. Open a pull request with one change. Say what changed and why, and point out any change to values, checks, the glossary or the disclaimer. Say if a language model helped.

New packages need a license that works with [Apache-2.0](LICENSE). CI checks this.

Spanish text needs a review by the maintainer, and by someone with medical experience before a release.
