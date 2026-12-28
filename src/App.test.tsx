// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App";

const english =
  "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.";
const spanish =
  "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.";

// jsdom has no layout, so a test says when the size of an element changes.
let resized: () => void;
let measured: Element | undefined;

beforeEach(() => {
  mockIPC(() => null);
  Element.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resized = callback;
      }
      observe(element: Element) {
        measured = element;
      }
      disconnect() {}
    },
  );
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test.each([
  ["en-US", "en", english],
  ["es", "es", spanish],
  ["es-MX", "es", spanish],
  ["fr-FR", "en", english],
  ["est", "en", english],
])("a computer set to %s starts in %s", (locale, language, disclaimer) => {
  vi.spyOn(navigator, "language", "get").mockReturnValue(locale);
  render(<App languages={["en", "es"]} />);
  expect(screen.getByText(disclaimer)).toBeDefined();
  expect(document.documentElement.lang).toBe(language);
});

test("the app remembers a chosen language over the computer's language", () => {
  const locale = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("en-US");
  render(<App languages={["en", "es"]} />);
  fireEvent.click(screen.getByLabelText("Español"));
  cleanup();

  render(<App languages={["en", "es"]} />);
  expect(screen.getByText(spanish)).toBeDefined();
  fireEvent.click(screen.getByLabelText("English"));
  cleanup();

  locale.mockReturnValue("es-MX");
  render(<App languages={["en", "es"]} />);
  expect(screen.getByText(english)).toBeDefined();
});

test("the app follows the computer's language until the reader chooses one", () => {
  const locale = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("es-MX");
  render(<App languages={["en", "es"]} />);
  cleanup();

  locale.mockReturnValue("en-US");
  render(<App languages={["en", "es"]} />);
  expect(screen.getByText(english)).toBeDefined();
});

test("the app ignores a saved language it does not support", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("es-MX");
  localStorage.setItem("language", "fr");
  render(<App languages={["en", "es"]} />);
  expect(screen.getByText(spanish)).toBeDefined();
});

test("a build without Spanish stays in English and offers no choice", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("es-MX");
  localStorage.setItem("language", "es");
  render(<App languages={["en"]} />);
  expect(screen.getByText(english)).toBeDefined();
  expect(document.documentElement.lang).toBe("en");
  expect(screen.queryByLabelText("Español")).toBeNull();
  expect(screen.queryByLabelText("English")).toBeNull();
});

// The sizes that the app asked the backend for, since the last call.
function watchZoom() {
  const zooms: unknown[] = [];
  mockIPC((command, input) => {
    if (command === "set_zoom") zooms.push((input as { zoom: number }).zoom);
    return null;
  });
  return () => zooms.splice(0);
}

test("the reader can make everything larger and smaller, up to 300%", () => {
  const zooms = watchZoom();
  render(<App languages={["en", "es"]} />);
  expect(zooms()).toEqual([1]);

  const press = (key: string) =>
    fireEvent.keyDown(window, { key, ctrlKey: true });
  for (let count = 0; count < 9; count += 1) press("+");
  expect(zooms()).toEqual([1.25, 1.5, 1.75, 2, 2.5, 3]);
  press("-");
  expect(zooms()).toEqual([2.5]);
  press("=");
  expect(zooms()).toEqual([3]);
  press("0");
  expect(zooms()).toEqual([1]);
  press("-");
  expect(zooms()).toEqual([]);
});

test("the app remembers the size, and ignores a size it does not support", () => {
  const zooms = watchZoom();
  render(<App languages={["en", "es"]} />);
  fireEvent.keyDown(window, { key: "+", ctrlKey: true });
  cleanup();
  zooms();
  render(<App languages={["en", "es"]} />);
  expect(zooms()).toEqual([1.25]);
  cleanup();

  localStorage.setItem("zoom", "50");
  render(<App languages={["en", "es"]} />);
  expect(zooms()).toEqual([1]);
});

test("the size changes only with the shortcut, and typing still works", () => {
  const zooms = watchZoom();
  render(<App languages={["en", "es"]} />);
  zooms();
  // `fireEvent` returns false if the app took the key for itself.
  expect(fireEvent.keyDown(window, { key: "+" })).toBe(true);
  const altGr = { ctrlKey: true, altKey: true };
  expect(fireEvent.keyDown(window, { key: "+", ...altGr })).toBe(true);
  expect(fireEvent.keyDown(window, { key: "c", ctrlKey: true })).toBe(true);
  expect(zooms()).toEqual([]);
  expect(fireEvent.keyDown(window, { key: "+", ctrlKey: true })).toBe(false);
  expect(zooms()).toEqual([1.25]);
});

test("the shortcut uses the Command key on a Mac", () => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
  const zooms = watchZoom();
  render(<App languages={["en", "es"]} />);
  zooms();
  fireEvent.keyDown(window, { key: "+", ctrlKey: true });
  expect(zooms()).toEqual([]);
  fireEvent.keyDown(window, { key: "+", metaKey: true });
  expect(zooms()).toEqual([1.25]);
});

test("the reader can switch language in both directions", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("en-US");
  render(<App languages={["en", "es"]} />);

  fireEvent.click(screen.getByLabelText("Español"));
  expect(screen.getByText(spanish)).toBeDefined();
  expect(screen.queryByText(english)).toBeNull();
  expect(screen.getByRole("group", { name: "Idioma" })).toBeDefined();
  expect(document.documentElement.lang).toBe("es");

  fireEvent.click(screen.getByLabelText("English"));
  expect(screen.getByText(english)).toBeDefined();
  expect(screen.queryByText(spanish)).toBeNull();
});

test("the browser knows how much of the window the disclaimer covers", () => {
  render(<App languages={["en", "es"]} />);
  const footer = screen.getByText(english);
  expect(measured).toBe(footer);
  const height = vi.spyOn(footer, "getBoundingClientRect");
  for (const covered of [57, 108.4]) {
    height.mockReturnValue(new DOMRect(0, 0, 800, covered));
    resized();
    expect(document.documentElement.style.scrollPaddingBottom).toBe(
      `${Math.ceil(covered)}px`,
    );
  }
});

test("the buttons change the text size and keep the focus at both ends", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("es");
  const zooms = watchZoom();
  render(<App languages={["en", "es"]} />);
  zooms();
  const larger = screen.getByRole("button", { name: "Texto más grande" });
  const smaller = screen.getByRole("button", { name: "Texto más pequeño" });

  for (let count = 0; count < 9; count += 1) fireEvent.click(larger);
  expect(zooms()).toEqual([1.25, 1.5, 1.75, 2, 2.5, 3]);
  expect(larger.getAttribute("aria-disabled")).toBe("true");
  expect(document.activeElement).toBe(larger);

  fireEvent.click(smaller);
  fireEvent.keyDown(window, { key: "-", ctrlKey: true });
  expect(zooms()).toEqual([2.5, 2]);
  expect(localStorage.getItem("zoom")).toBe("2");

  fireEvent.keyDown(window, { key: "0", ctrlKey: true });
  zooms();
  fireEvent.click(smaller);
  expect(zooms()).toEqual([]);
  expect(smaller.getAttribute("aria-disabled")).toBe("true");
});

test("a pressed size button stays in view, once for each press", () => {
  vi.stubGlobal("requestAnimationFrame", (run: () => void) => run());
  render(<App languages={["en", "es"]} />);
  const larger = screen.getByRole("button", { name: "Larger text" });
  larger.scrollIntoView = vi.fn();
  fireEvent.click(larger);
  expect(larger.scrollIntoView).not.toHaveBeenCalled();
  fireEvent(window, new Event("resize"));
  // The reader makes the window larger later, and must not lose the place in the document.
  fireEvent(window, new Event("resize"));
  expect(larger.scrollIntoView).toHaveBeenCalledTimes(1);
});

test("the reader can open the licenses from the first screen", async () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("es");
  let count = 0;
  mockIPC((command) => (command === "licenses" ? `Texts ${++count}` : null));
  render(<App languages={["en", "es"]} />);
  const details = screen.getByText("Licencias").closest("details")!;
  expect(count).toBe(0);
  fireEvent(details, new Event("toggle"));
  expect((await screen.findByText("Texts 1")).lang).toBe("en");
  fireEvent(details, new Event("toggle"));
  expect(count).toBe(1);
});
