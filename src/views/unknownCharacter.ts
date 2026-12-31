import type { Page } from "../backend";

// Stands where the app could not read the text, or left out hidden text.
const unknownCharacter = "\uFFFD";

export const hasUnknownCharacter = (page: Page) =>
  page.lines.flat().some((part) => part.text.includes(unknownCharacter));
