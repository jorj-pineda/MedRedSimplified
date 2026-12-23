// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App";

const english =
  "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.";
const spanish =
  "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.";

beforeEach(() => mockIPC(() => null, { shouldMockEvents: true }));

afterEach(() => {
  cleanup();
  localStorage.clear();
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

test("the app remembers a chosen language over the computer's language", () => {
  const locale = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("en-US");
  render(<App />);
  fireEvent.click(screen.getByLabelText("Español"));
  cleanup();

  render(<App />);
  expect(screen.getByText(spanish)).toBeDefined();
  fireEvent.click(screen.getByLabelText("English"));
  cleanup();

  locale.mockReturnValue("es-MX");
  render(<App />);
  expect(screen.getByText(english)).toBeDefined();
});

test("the app follows the computer's language until the reader chooses one", () => {
  const locale = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("es-MX");
  render(<App />);
  cleanup();

  locale.mockReturnValue("en-US");
  render(<App />);
  expect(screen.getByText(english)).toBeDefined();
});

test("the app ignores a saved language it does not support", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("es-MX");
  localStorage.setItem("language", "fr");
  render(<App />);
  expect(screen.getByText(spanish)).toBeDefined();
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
