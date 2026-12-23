// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { App } from "./App";

const english =
  "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.";
const spanish =
  "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

test.each([
  ["en-US", "en", english],
  ["es", "es", spanish],
  ["es-MX", "es", spanish],
  ["fr-FR", "en", english],
  ["est", "en", english],
])("a computer set to %s starts in %s", (locale, language, disclaimer) => {
  vi.spyOn(navigator, "language", "get").mockReturnValue(locale);
  render(<App />);
  expect(screen.getByText(disclaimer)).toBeDefined();
  expect(document.documentElement.lang).toBe(language);
});

test("the reader can switch language in both directions", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("en-US");
  render(<App />);

  fireEvent.click(screen.getByLabelText("Español"));
  expect(screen.getByText(spanish)).toBeDefined();
  expect(screen.queryByText(english)).toBeNull();
  expect(screen.getByRole("group", { name: "Idioma" })).toBeDefined();
  expect(document.documentElement.lang).toBe("es");

  fireEvent.click(screen.getByLabelText("English"));
  expect(screen.getByText(english)).toBeDefined();
  expect(screen.queryByText(spanish)).toBeNull();
});
