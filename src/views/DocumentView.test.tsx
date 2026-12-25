// @vitest-environment jsdom
import type { Channel } from "@tauri-apps/api/core";
import { mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Box, FileDrag, OpenError, Part, Value } from "../backend";
import { strings } from "../strings";
import { DocumentView } from "./DocumentView";

const plain = (text: string): Part => ({ text, value: null });
const page = (...lines: string[]) => ({
  lines: lines.map((line) => [plain(line)]),
  hasHiddenText: false,
});
const report = {
  id: 1,
  name: "report.pdf",
  pages: [page("Take 5 mg BID", "Return 03/04/2026"), page("Glucose 98 mg/dL")],
};

// Each command returns its value, or rejects when the value is an Error.
let answers: Record<string, unknown>;
let calls: [string, unknown][];
let drags: Channel<FileDrag>;

beforeEach(() => {
  answers = { choose_document: report, page_image: new ArrayBuffer(8) };
  calls = [];
  mockIPC((command, payload) => {
    calls.push([command, payload]);
    if (command === "watch_file_drags") {
      drags = (payload as { channel: Channel<FileDrag> }).channel;
    }
    const answer = answers[command];
    if (answer instanceof Error) throw answer.message;
    return typeof answer === "function" ? answer(payload) : answer;
  });
  let images = 0;
  URL.createObjectURL = vi.fn(() => `blob:${++images}`);
  URL.revokeObjectURL = vi.fn();
});

afterEach(cleanup);

const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));

test.each(["en", "es"] as const)(
  "shows the exact text beside the page image in %s",
  async (language) => {
    const text = strings[language];
    render(<DocumentView text={text} />);
    click(text.openFile);

    const line = await screen.findByText("Take 5 mg BID");
    expect(line.closest("[lang]")?.getAttribute("lang")).toBe("en");
    expect(screen.getByText("Return 03/04/2026")).toBeDefined();
    expect(await screen.findByAltText(text.originalPage)).toBeDefined();
    expect(calls).toContainEqual(["page_image", { document: 1, page: 0 }]);
    expect(screen.getByText(text.compareWithPage)).toBeDefined();
  },
);

const box: Box = { left: 0.1, top: 0.2, width: 0.3, height: 0.05 };
const value = (text: string, change: Partial<Value> = {}): Part => ({
  text,
  value: {
    kind: "amount",
    explanation: { en: "", es: "" },
    boxes: [box],
    ...change,
  },
});
const bid = value("BID", {
  kind: "term",
  explanation: { en: "twice a day", es: "dos veces al día" },
});
const medicines = {
  id: 1,
  name: "medicines.pdf",
  pages: [
    {
      hasHiddenText: false,
      lines: [
        [plain("Take "), value("5 mg"), plain(" "), bid, plain(".")],
        [
          plain("Then "),
          value("once", { kind: "term", explanation: null, boxes: [] }),
        ],
      ],
    },
    page("Return"),
  ],
};
const description = (button: HTMLElement) => {
  const ids = button.getAttribute("aria-describedby")?.split(" ") ?? [];
  const texts = ids.map((id) => document.getElementById(id)?.textContent);
  return texts.map((text) => text?.trim()).join(" ");
};
const pressed = () =>
  screen.queryAllByRole("button", { pressed: true }).map((b) => b.textContent);

async function openMedicines(language: "en" | "es") {
  answers.choose_document = medicines;
  const view = render(<DocumentView text={strings[language]} />);
  click(strings[language].openFile);
  fireEvent.load(await screen.findByAltText(strings[language].originalPage));
  return view;
}

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

test.each([
  ["en", "Take 5 mg BID (twice a day).", "Then once (not clear)"],
  ["es", "Take 5 mg BID (dos veces al día).", "Then once (no está claro)"],
] as const)("explains values beside the exact text in %s", async (...row) => {
  const [language, first, second] = row;
  const text = strings[language];
  const { container } = await openMedicines(language);
  const lines = [...container.querySelectorAll(".lines p")];
  expect(lines.map((line) => line.textContent)).toEqual([first, second]);

  const button = screen.getByRole("button", { name: "BID" });
  expect(button.closest("[lang]")?.getAttribute("lang")).toBe("en");
  const explanation = button.nextElementSibling;
  expect(explanation?.getAttribute("lang")).toBe(language);
  // A screen reader says the explanation, or "not clear", with the button.
  expect(description(button)).toBe(`(${bid.value?.explanation?.[language]})`);
  const once = screen.getByRole("button", { name: "once" });
  expect(description(once)).toBe(`(${text.unclear})`);
  const amount = screen.getByRole("button", { name: "5 mg" });
  expect(amount.getAttribute("aria-describedby")).toBeNull();
  expect(screen.getByText(text.staysInEnglish)).toBeDefined();
  expect(screen.getByText(text.unclearNote)).toBeDefined();
  expect(screen.getByText(text.selectValue)).toBeDefined();
});

test("marks the place of the selected value until the reader clears it", async () => {
  const { container } = await openMedicines("en");
  const marks = () => [...container.querySelectorAll<HTMLElement>(".mark")];
  expect(marks()).toEqual([]);

  click("BID");
  expect(pressed()).toEqual(["BID"]);
  expect(marks()).toHaveLength(1);
  expect(marks()[0].style.left).toBe("10%");
  expect(marks()[0].style.top).toBe("20%");
  expect(marks()[0].style.width).toBe("30%");
  expect(marks()[0].style.height).toBe("5%");
  expect(Element.prototype.scrollIntoView).toHaveBeenCalledTimes(1);

  click("5 mg");
  expect(pressed()).toEqual(["5 mg"]);
  click("5 mg");
  expect(pressed()).toEqual([]);
  expect(marks()).toEqual([]);

  click("BID");
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(pressed()).toEqual([]);
  expect(marks()).toEqual([]);
  // The reader goes back to the value in the text.
  const scrolled = vi.mocked(Element.prototype.scrollIntoView).mock.contexts;
  expect(scrolled.at(-1)).toBe(screen.getByRole("button", { name: "BID" }));
});

test("says so when it cannot show the place of a value", async () => {
  const { container } = await openMedicines("es");
  expect(screen.queryByText(strings.es.noPlace)).toBeNull();
  click("once");
  const note = screen.getByText(strings.es.noPlace);
  expect(note.getAttribute("lang")).toBe("es");
  expect(description(screen.getByRole("button", { name: "once" }))).toBe(
    `(${strings.es.unclear}) ${strings.es.noPlace}`,
  );
  expect(container.querySelector(".mark")).toBeNull();
  click("BID");
  expect(screen.queryByText(strings.es.noPlace)).toBeNull();
});

test("keeps the page and the selection when the language changes", async () => {
  const view = await openMedicines("en");
  click("BID");
  view.rerender(<DocumentView text={strings.es} />);
  expect(pressed()).toEqual(["BID"]);
  expect(view.container.querySelectorAll(".mark")).toHaveLength(1);
  expect(screen.getByText("(dos veces al día)")).toBeDefined();
  expect(screen.queryByText("(twice a day)")).toBeNull();

  click(strings.es.nextPage);
  view.rerender(<DocumentView text={strings.en} />);
  expect(screen.getByText("Page 2 of 2")).toBeDefined();
  click(strings.en.previousPage);
  expect(pressed()).toEqual([]);
});

const boxes = ["☑", "☐", "☒", "○", "◉", "□", "■", "✓", "✔", "[x] Rest", "[ ]"];

test.each(["en", "es"] as const)(
  "warns about check boxes only on a page that has them in %s",
  async (language) => {
    const text = strings[language];
    answers.choose_document = {
      ...report,
      pages: [page("Rest [5 mg] or [a]"), ...boxes.map((box) => page(box))],
    };
    render(<DocumentView text={text} />);
    click(text.openFile);
    await screen.findByText("Rest [5 mg] or [a]");
    expect(screen.queryByText(text.checkBoxes)).toBeNull();
    for (const box of boxes) {
      click(text.nextPage);
      expect(screen.getByText(box)).toBeDefined();
      expect(screen.getByText(text.checkBoxes)).toBeDefined();
    }
  },
);

test.each(["en", "es"] as const)(
  "keeps warnings outside the closed part of the notes in %s",
  async (language) => {
    const text = strings[language];
    const lines = [
      [plain("☐ Take \uFFFD mg "), value("BID", { explanation: null })],
    ];
    const noBoxes = [[value("5 mg", { boxes: [] })]];
    answers.choose_document = {
      ...report,
      pages: [
        { lines, hasHiddenText: true },
        { lines: noBoxes, hasHiddenText: false },
      ],
    };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    await screen.findByText(text.checkBoxes);
    const details = () => container.querySelector("details");
    const warnings = () =>
      [...container.querySelectorAll(".warnings li")].map((w) => w.textContent);
    expect(container.querySelectorAll(".note")).toHaveLength(1);
    expect(warnings()).toEqual([
      text.checkBoxes,
      text.unclearNote,
      text.unknownCharacter,
      text.hiddenText,
    ]);
    expect(details()?.open).toBe(false);
    const always = screen.getByText(text.staysInEnglish);
    expect(details()?.contains(always)).toBe(false);
    expect(details()?.textContent).toContain(text.compareWithPage);
    expect(details()?.textContent).toContain(text.selectValue);

    click(text.nextPage);
    expect(warnings()).toEqual([text.noPlacesOnPage]);
    expect(details()?.textContent).not.toContain(text.selectValue);
  },
);

test("says that it cannot show a place when the page image fails", async () => {
  answers.choose_document = medicines;
  answers.page_image = new Error("unreadable");
  render(<DocumentView text={strings.es} />);
  click(strings.es.openFile);
  await screen.findByRole("alert");
  expect(screen.getByText(strings.es.noPlacesOnPage)).toBeDefined();
  expect(screen.queryByText(strings.es.noPlace)).toBeNull();
  click("BID");
  expect(screen.getByText(strings.es.noPlace)).toBeDefined();
});

test("never shows the image of another page", async () => {
  const finish: ((image: ArrayBuffer) => void)[] = [];
  answers.page_image = ({ page }: { page: number }) =>
    new Promise((resolve) => (finish[page] = resolve));
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  await screen.findByText("Take 5 mg BID");
  click("Next page");
  expect(screen.getByText("Glucose 98 mg/dL")).toBeDefined();
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
  expect(screen.getByText("Page 2 of 2")).toBeDefined();

  // The image of page 1 arrives late, after the reader moved to page 2.
  await act(async () => finish[0](new ArrayBuffer(1)));
  expect(screen.queryByAltText("Original page")).toBeNull();
  await act(async () => finish[1](new ArrayBuffer(2)));
  const image = await screen.findByAltText("Original page");
  expect(image.getAttribute("src")).toBe("blob:1");
  const shown = vi.mocked(URL.createObjectURL).mock.calls[0][0] as Blob;
  expect(shown.size).toBe(2);

  click("Previous page");
  expect(screen.queryByAltText("Original page")).toBeNull();
  expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:1");
});

test.each(Object.keys(strings.en.errors) as OpenError[])(
  "explains the error %s in both languages",
  async (error) => {
    answers.choose_document = new Error(error);
    const view = render(<DocumentView text={strings.en} />);
    click("Choose a PDF");
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe(strings.en.errors[error]);
    view.rerender(<DocumentView text={strings.es} />);
    expect(alert.textContent).toBe(strings.es.errors[error]);
  },
);

test("keeps the open document when the reader cancels the file picker", async () => {
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  await screen.findByText("Take 5 mg BID");

  answers.choose_document = null;
  click("Open another PDF");
  await act(async () => {});
  expect(screen.getByText("Take 5 mg BID")).toBeDefined();
});

test("removes the old document when the next one fails", async () => {
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  await screen.findByText("Take 5 mg BID");

  answers.choose_document = new Error("notAPdf");
  click("Open another PDF");
  await screen.findByRole("alert");
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
});

test("opens a dropped file", async () => {
  answers.open_dropped = report;
  const { container } = render(<DocumentView text={strings.en} />);
  act(() => drags.onmessage({ stage: "over" }));
  expect(container.querySelector(".dragging")).not.toBeNull();
  act(() => drags.onmessage({ stage: "dropped", drop: 3 }));
  expect(await screen.findByText("Take 5 mg BID")).toBeDefined();
  expect(container.querySelector(".dragging")).toBeNull();
  expect(calls).toContainEqual(["open_dropped", { drop: 3 }]);
});

test("opens the latest file when another drop arrives too soon", async () => {
  const finish: ((document: unknown) => void)[] = [];
  answers.open_dropped = ({ drop }: { drop: number }) =>
    new Promise((resolve) => (finish[drop] = resolve));
  render(<DocumentView text={strings.en} />);
  act(() => drags.onmessage({ stage: "dropped", drop: 1 }));
  act(() => drags.onmessage({ stage: "dropped", drop: 2 }));
  act(() => drags.onmessage({ stage: "dropped", drop: 3 }));
  await act(async () => finish[1](report));
  const latest = { id: 3, name: "latest.pdf", pages: [page("Take 7 mg")] };
  await act(async () => finish[3](latest));
  expect(await screen.findByText("Take 7 mg")).toBeDefined();
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
  expect(finish[2]).toBeUndefined();
});

test("closing removes the text and tells the backend to forget the file", async () => {
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  await screen.findByText("Take 5 mg BID");
  click("Close document");
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
  expect(calls.map(([command]) => command)).toContain("close_document");
});

test("warns about hidden text, unknown characters, and pages without text", async () => {
  const text = strings.en;
  answers.choose_document = {
    ...report,
    pages: [
      page("Take \uFFFD mg"),
      { ...page("Take 5 mg"), hasHiddenText: true },
      page(),
    ],
  };
  render(<DocumentView text={text} />);
  click(text.openFile);
  expect(await screen.findByText(text.unknownCharacter)).toBeDefined();
  expect(screen.queryByText(text.hiddenText)).toBeNull();
  click(text.nextPage);
  expect(screen.getByText(text.hiddenText)).toBeDefined();
  expect(screen.queryByText(text.unknownCharacter)).toBeNull();
  click(text.nextPage);
  expect(screen.getByText(text.noText)).toBeDefined();
});

test("says so when the page image cannot be shown", async () => {
  answers.page_image = new Error("unreadable");
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  expect((await screen.findByRole("alert")).textContent).toBe(
    strings.en.pageImageFailed,
  );
  expect(screen.getByText("Take 5 mg BID")).toBeDefined();
});
