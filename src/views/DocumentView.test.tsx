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
import marks from "../../tests/check-boxes.json";
import { strings } from "../strings";
import { DocumentView } from "./DocumentView";

const plain = (text: string): Part => ({ text, value: null });
// Each line is a segment of its own.
const segments = (count: number) =>
  Array.from({ length: count }, (_, start) => ({ start, end: start + 1 }));
const nothingUnread = {
  unread: [],
  unordered: 0,
  isUnread: false,
  unreadLines: [],
  mixedLines: [],
};
const page = (...lines: string[]) => ({
  lines: lines.map((line) => [plain(line)]),
  segments: segments(lines.length),
  hasHiddenText: false,
  ...nothingUnread,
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
let windowClose: Channel<null>;

beforeEach(() => {
  answers = { choose_document: report, page_image: new ArrayBuffer(8) };
  calls = [];
  mockIPC((command, payload) => {
    calls.push([command, payload]);
    if (command === "watch_file_drags") {
      drags = (payload as { channel: Channel<FileDrag> }).channel;
    }
    if (command === "watch_window_close") {
      windowClose = (payload as { channel: Channel<null> }).channel;
    }
    const answer = answers[command];
    if (answer instanceof Error) throw answer.message;
    return typeof answer === "function" ? answer(payload) : answer;
  });
  let images = 0;
  URL.createObjectURL = vi.fn(() => `blob:${++images}`);
  URL.revokeObjectURL = vi.fn();

  // jsdom has no dialogs. These do what a browser does, apart from making the page inert. A
  // browser also sends "close" a little later.
  let before: Element | null = null;
  HTMLDialogElement.prototype.showModal = function () {
    if (this.open) return;
    before = document.activeElement;
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    if (!this.open) return;
    this.open = false;
    if (before instanceof HTMLElement) before.focus();
    setTimeout(() => this.dispatchEvent(new Event("close")));
  };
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
      ...nothingUnread,
      segments: segments(2),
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

// The Rust tests check the same marks, which keep a line in English.
const boxes = marks.checkBoxes.map((mark) => `${mark} Rest`);

test.each(["en", "es"] as const)(
  "warns about check boxes only on a page that has them in %s",
  async (language) => {
    const text = strings[language];
    answers.choose_document = {
      ...report,
      pages: [page(...marks.otherText), ...boxes.map((box) => page(box))],
    };
    render(<DocumentView text={text} />);
    click(text.openFile);
    await screen.findByText(marks.otherText[0]);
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
        { lines, segments: segments(1), hasHiddenText: true, ...nothingUnread },
        {
          lines: noBoxes,
          segments: segments(1),
          hasHiddenText: false,
          ...nothingUnread,
        },
      ],
    };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    await screen.findByText(text.checkBoxes);
    const details = () => container.querySelector("details");
    const warnings = () =>
      [...container.querySelectorAll(".warnings li")].map((w) => w.textContent);
    expect(container.querySelectorAll(".page .note")).toHaveLength(1);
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

test.each(["en", "es"] as const)(
  "marks what it could not read in %s",
  async (language) => {
    const text = strings[language];
    const unread = [{ left: 0.1, top: 0.2, width: 0.3, height: 0.05 }];
    answers.choose_document = {
      ...report,
      pages: [
        { ...page("Take 5 mg"), unread },
        page("Rest"),
        { ...page(), unread },
      ],
    };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    const areas = () => [...container.querySelectorAll<HTMLElement>(".unread")];
    const note = `${text.unreadAreas} ${text.unreadAreasMarked}`;
    expect(container.querySelector(".warnings")?.textContent).toBe(note);
    expect(areas()).toHaveLength(1);
    const { left, top, width, height } = areas()[0].style;
    expect([left, top, width, height]).toEqual(["10%", "20%", "30%", "5%"]);
    // Only the place of a selected value moves the page.
    expect(Element.prototype.scrollIntoView).not.toHaveBeenCalled();

    click(text.nextPage);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(screen.queryByText(note)).toBeNull();
    expect(areas()).toEqual([]);

    // The note about a page without text already sends the reader to the page.
    click(text.nextPage);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(screen.getByText(text.noText)).toBeDefined();
    expect(areas()).toEqual([]);
  },
);

const area: Box = { left: 0.5, top: 0.6, width: 0.2, height: 0.1 };
const marked = {
  ...page("", "", ""),
  lines: [
    [plain("Zorvexa "), value("5 mg"), plain(" daily")],
    [plain("Aspirin "), value("81 mg"), plain(" daily")],
    [plain("Rest.")],
  ],
  // The first two lines belong together, so the numbers of lines and segments differ.
  segments: [
    { start: 0, end: 2 },
    { start: 2, end: 3 },
  ],
  unread: [area],
  unreadLines: [1, 2],
  mixedLines: [0],
};

test.each(["en", "es"] as const)(
  "sends the reader to the page for the marked lines in %s, with exact doses",
  async (language) => {
    const text = strings[language];
    answers.choose_document = { ...report, pages: [marked] };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    await screen.findByText("Rest.", { exact: false });
    // The page itself says it, so a document of one page needs no list.
    expect(screen.queryByText(text.pagesWithUnreadAreas("1"))).toBeNull();
    const lines = [...container.querySelectorAll(".lines p")];
    expect(lines.map((line) => line.textContent)).toEqual([
      `Zorvexa 5 mg daily${text.mixedLine}`,
      `Aspirin 81 mg daily${text.unreadLine}`,
      `Rest.${text.unreadLine}`,
    ]);
    expect(screen.getAllByText(text.unreadLine)[0].lang).toBe(language);
    expect(screen.getByText(text.mixedLine).lang).toBe(language);
  },
);

test.each(["en", "es"] as const)(
  "names the pages with unread places above every page in %s",
  async (language) => {
    const text = strings[language];
    const whole = [{ left: 0, top: 0, width: 1, height: 1 }];
    const unchecked = { ...page("Take 5 mg"), isUnread: true, unread: whole };
    const scan = { ...page(), isUnread: true, unread: whole };
    const pages = [
      marked,
      page("Walk."),
      marked,
      marked,
      marked,
      unchecked,
      scan,
    ];
    answers.choose_document = { ...report, pages };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    for (let number = 1; number <= pages.length; number++) {
      fireEvent.load(await screen.findByAltText(text.originalPage));
      expect(isShown(text.pagesWithUnreadAreas("1, 3–5"))).toBe(true);
      expect(isShown(text.unreadPages("6–7"))).toBe(true);
      expect(isShown(text.unreadPage)).toBe(number === 6);
      expect(isShown(text.noText)).toBe(number === 7);
      const marks = container.querySelectorAll(".unread").length;
      expect(marks).toBe([1, 3, 4, 5, 6].includes(number) ? 1 : 0);
      if (number < pages.length) click(text.nextPage);
    }
  },
);

test.each(["en", "es"] as const)(
  "names the pages with words that it could not read in %s",
  async (language) => {
    const text = strings[language];
    const whole = [{ left: 0, top: 0, width: 1, height: 1 }];
    const pages = [
      page("Walk."),
      page("Rest.", "Take \uFFFD tablet"),
      marked,
      { ...page("Take \uFFFD"), isUnread: true, unread: whole },
      page("Drink water."),
    ];
    answers.choose_document = { ...report, pages };
    render(<DocumentView text={text} />);
    click(text.openFile);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(isShown(text.pagesWithUnreadAreas("2–3"))).toBe(true);
    expect(isShown(text.unreadPages("4"))).toBe(true);
    expect(isShown(text.unknownCharacter)).toBe(false);
    click(text.nextPage);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(isShown(text.unknownCharacter)).toBe(true);
  },
);

test.each(["en", "es"] as const)(
  "tells lost order from unread places in %s, with exact doses",
  async (language) => {
    const text = strings[language];
    const unordered = {
      ...page("Aspirin 325 mg"),
      unread: [area],
      unordered: 1,
    };
    const both = { ...unordered, unread: [area, area] };
    answers.choose_document = {
      ...report,
      pages: [unordered, page("Rest."), both, marked],
    };
    const { container } = render(<DocumentView text={text} />);
    click(text.openFile);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(isShown(text.pagesWithUnorderedAreas("1, 3"))).toBe(true);
    expect(isShown(text.pagesWithUnreadAreas("3–4"))).toBe(true);

    const warnings = () =>
      [...container.querySelectorAll(".warnings li")].map(
        (warning) => warning.textContent,
      );
    const unread = `${text.unreadAreas} ${text.unreadAreasMarked}`;
    const lost = `${text.unorderedAreas} ${text.unreadAreasMarked}`;
    expect(warnings()).toEqual([lost]);
    expect(container.querySelectorAll(".unread")).toHaveLength(1);
    expect(container.querySelector(".lines")?.textContent).toBe(
      "Aspirin 325 mg",
    );

    click(text.nextPage);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(warnings()).toEqual([]);

    click(text.nextPage);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(warnings()).toEqual([unread, lost]);
    expect(container.querySelectorAll(".unread")).toHaveLength(2);
  },
);

test.each([false, true])(
  "lists pages with lost order, when another page is unread: %s",
  async (isUnread) => {
    const text = strings.en;
    const unordered = {
      ...page("Aspirin 325 mg"),
      unread: [area],
      unordered: 1,
    };
    const last = isUnread ? { ...unordered, isUnread } : page("Rest.");
    answers.choose_document = { ...report, pages: [unordered, last] };
    render(<DocumentView text={text} />);
    click(text.openFile);
    fireEvent.load(await screen.findByAltText(text.originalPage));
    expect(isShown(text.pagesWithUnorderedAreas("1"))).toBe(true);
    expect(isShown(text.unreadPages("2"))).toBe(isUnread);
  },
);

test("says nothing about unread places when there are none", async () => {
  const { container } = await openReport();
  expect(container.querySelectorAll(".note")).toHaveLength(1);
  expect(container.querySelector(".line-note")).toBeNull();
});

test("does not speak of marks when the page image fails", async () => {
  const unread = [{ left: 0.1, top: 0.2, width: 0.3, height: 0.05 }];
  answers.choose_document = {
    ...report,
    pages: [{ ...page("Take 5 mg"), unread }],
  };
  answers.page_image = new Error("unreadable");
  const { container } = render(<DocumentView text={strings.es} />);
  click(strings.es.openFile);
  await screen.findByRole("alert");
  const warnings = container.querySelector(".warnings");
  expect(warnings?.textContent).toBe(strings.es.unreadAreas);
});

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

const commands = () => calls.map(([command]) => command);
const times = (command: string) =>
  commands().filter((name) => name === command).length;
const isShown = (text: string) => screen.queryByText(text) !== null;
const drop = (number: number) =>
  act(async () => drags.onmessage({ stage: "dropped", drop: number }));
const tryToCloseWindow = () => act(async () => windowClose.onmessage(null));
// Waits for the work that starts after the click.
const press = (name: string) => act(async () => void click(name));
const no = () => press(strings.en.keepOpen);
const yes = () => press(strings.en.confirmClose);
// What Escape does in a browser.
const closeEvents = () => new Promise((resolve) => setTimeout(resolve, 5));
const escape = () =>
  act(async () => {
    document.querySelector("dialog")?.close();
    await closeEvents();
  });

async function openReport(language: "en" | "es" = "en") {
  const view = render(<DocumentView text={strings[language]} />);
  await press(strings[language].openFile);
  expect(isShown("Take 5 mg BID")).toBe(true);
  return view;
}

const other = { id: 2, name: "other.pdf", pages: [page("Take 7 mg")] };

// Every way to discard a document, with the command that does it.
const waysToDiscard: [string, () => Promise<void>, string][] = [
  ["the close button", () => press("Close document"), "close_document"],
  ["another PDF", () => press("Open another PDF"), "choose_document"],
  ["a dropped file", () => drop(1), "open_dropped"],
  ["closing the window", tryToCloseWindow, "close_window"],
];

test.each(waysToDiscard)(
  "%s discards the document only after a yes",
  async (_, discard, command) => {
    await openReport();
    answers.choose_document = answers.open_dropped = other;
    const before = times(command);
    for (const keep of [no, escape]) {
      await discard();
      expect(screen.getByRole("dialog").textContent).toContain(
        strings.en.nothingIsSaved,
      );
      expect(times(command)).toBe(before);
      await keep();
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(isShown("Take 5 mg BID")).toBe(true);
      expect(times(command)).toBe(before);
    }
    await discard();
    await yes();
    expect(times(command)).toBe(before + 1);
    expect(screen.queryByRole("dialog")).toBeNull();
    if (command !== "close_window") {
      expect(isShown("Take 5 mg BID")).toBe(false);
    }
  },
);

test.each(waysToDiscard.slice(2))(
  "%s needs no answer when no document is open",
  async (_, discard, command) => {
    render(<DocumentView text={strings.en} />);
    answers.open_dropped = other;
    await discard();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(times(command)).toBe(1);
  },
);

test.each(["en", "es"] as const)(
  "the question in %s starts on the safe answer and gives the focus back",
  async (language) => {
    const text = strings[language];
    await openReport(language);
    const button = screen.getByRole("button", { name: text.close });
    button.focus();
    await press(text.close);
    const dialog = screen.getByRole("dialog", { name: text.closeQuestion });
    expect(dialog.getAttribute("aria-describedby")).toBe(
      screen.getByText(text.nothingIsSaved).id,
    );
    expect(document.activeElement?.textContent).toBe(text.keepOpen);
    await press(text.keepOpen);
    expect(document.activeElement).toBe(button);
  },
);

test("Escape in the question keeps the selected value", async () => {
  await openMedicines("en");
  click("BID");
  await press("Close document");
  fireEvent.keyDown(document.body, { key: "Escape" });
  await escape();
  expect(pressed()).toEqual(["BID"]);
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(pressed()).toEqual([]);
});

// The backend opens a file until the test calls the result.
function openSlowly(command: string) {
  let finish: (document: unknown) => void = () => {};
  answers[command] = () => new Promise((resolve) => (finish = resolve));
  return (document: unknown) => act(async () => finish(document));
}

test.each(["en", "es"] as const)(
  "stops opening the first document in %s",
  async (language) => {
    const text = strings[language];
    render(<DocumentView text={text} />);
    expect(isShown(text.stopOpening)).toBe(false);
    openSlowly("choose_document");
    await press(text.openFile);
    expect(isShown(text.opening)).toBe(true);
    await press(text.stopOpening);
    expect(isShown(text.stopOpening)).toBe(false);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.activeElement?.textContent).toBe(text.openFile);

    answers.choose_document = report;
    await press(text.openFile);
    expect(isShown("Take 5 mg BID")).toBe(true);
  },
);

test("stopping keeps the old document and forgets a file that arrived later", async () => {
  await openReport();
  openSlowly("open_dropped");
  await drop(1);
  await yes();
  await drop(2);
  await press(strings.en.stopOpening);
  expect(isShown("Take 5 mg BID")).toBe(true);
  expect(isShown(strings.en.stopOpening)).toBe(false);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(times("open_dropped")).toBe(1);
  expect(document.activeElement?.textContent).toBe(strings.en.openAnother);
});

test.each([
  ["a document", other],
  ["nothing", null],
  ["an error", "tooSlow"],
])("a stop counts when the backend answers late with %s", async (_, late) => {
  await openReport();
  const finish = openSlowly("choose_document");
  await press("Open another PDF");
  await yes();
  let confirmStop: () => void = () => {};
  answers.stop_opening = () =>
    new Promise<void>((resolve) => (confirmStop = resolve));
  await press(strings.en.stopOpening);
  await finish(late === "tooSlow" ? Promise.reject(late) : late);
  // No other file can open before the backend knows about the stop.
  expect(isShown(strings.en.stopOpening)).toBe(true);
  await act(async () => confirmStop());
  expect(isShown(strings.en.stopOpening)).toBe(false);
  expect(isShown("Take 5 mg BID")).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
  // Only the first document was ever shown.
  expect(times("show_document")).toBe(1);
});

test("does not say that a PDF is opening while it asks about the next one", async () => {
  await openReport();
  const finish = openSlowly("open_dropped");
  await drop(1);
  await yes();
  await drop(2);
  await finish(Promise.reject("notAPdf"));
  expect(screen.getByRole("dialog")).toBeDefined();
  expect(isShown(strings.en.opening)).toBe(false);
  expect(isShown(strings.en.stopOpening)).toBe(false);
});

test("says that another PDF is opening until it can no longer stop", async () => {
  await openReport();
  const finish = openSlowly("choose_document");
  await press("Open another PDF");
  await yes();
  expect(isShown(strings.en.opening)).toBe(true);
  let show: () => void = () => {};
  answers.show_document = () =>
    new Promise<void>((resolve) => (show = resolve));
  await finish(other);
  expect(isShown(strings.en.opening)).toBe(false);
  expect(isShown(strings.en.stopOpening)).toBe(false);
  expect(isShown("Take 5 mg BID")).toBe(true);
  await act(async () => show());
  expect(isShown("Take 5 mg BID")).toBe(false);
  expect(calls).toContainEqual(["show_document", { document: other.id }]);
});

test("keeps the open document when the reader cancels the file picker", async () => {
  await openReport();
  answers.choose_document = null;
  await press("Open another PDF");
  await yes();
  expect(isShown("Take 5 mg BID")).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
});

test.each(["en", "es"] as const)(
  "keeps the old document and says why the new file failed in %s",
  async (language) => {
    const text = strings[language];
    await openReport(language);
    await press(text.nextPage);
    answers.open_dropped = new Error("notAPdf");
    await drop(1);
    await press(text.confirmClose);
    expect(isShown("Glucose 98 mg/dL")).toBe(true);
    expect(screen.getByRole("alert").textContent).toBe(
      `${text.stillOpen} ${text.errors.notAPdf}`,
    );

    // The next document takes the message away.
    answers.open_dropped = other;
    await drop(2);
    await press(text.confirmClose);
    expect(isShown("Take 7 mg")).toBe(true);
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

test("a second drop during the question takes the place of the first", async () => {
  answers.open_dropped = other;
  await openReport();
  await drop(1);
  await drop(2);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await yes();
  expect(isShown("Take 7 mg")).toBe(true);
  expect(calls.filter(([command]) => command === "open_dropped")).toEqual([
    ["open_dropped", { drop: 2 }],
  ]);

  // A "no" is about both files.
  await drop(3);
  await drop(4);
  await no();
  expect(times("open_dropped")).toBe(1);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a question right after a yes waits for its own answer", async () => {
  answers.open_dropped = other;
  await openReport();
  await drop(1);
  // The browser has not sent the "close" of the first question when the next one comes.
  await act(async () => {
    click(strings.en.confirmClose);
    await Promise.resolve();
  });
  await tryToCloseWindow();
  await act(closeEvents);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await yes();
  expect(times("close_window")).toBe(1);
});

test("Escape means keep after an earlier answer", async () => {
  await openReport();
  await press("Close document");
  await no();
  await act(closeEvents);
  await press("Close document");
  await escape();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(isShown("Take 5 mg BID")).toBe(true);
});

test("gives the focus back after a yes and a canceled picker", async () => {
  await openReport();
  const button = screen.getByRole("button", { name: "Open another PDF" });
  let cancel = () => {};
  answers.choose_document = () =>
    new Promise<null>((resolve) => (cancel = () => resolve(null)));
  await press("Open another PDF");
  await yes();
  expect(button.getAttribute("aria-disabled")).toBe("true");
  // A second press while the picker is open does nothing.
  const before = times("choose_document");
  await press("Open another PDF");
  expect(times("choose_document")).toBe(before);
  expect(screen.queryByRole("dialog")).toBeNull();
  await act(async () => cancel());
  expect(button.getAttribute("aria-disabled")).toBe("false");
  expect(document.activeElement).toBe(button);
});

test.each(["en", "es"] as const)(
  "never loses the focus when a document opens or closes in %s",
  async (language) => {
    const text = strings[language];
    render(<DocumentView text={text} />);
    expect(document.activeElement).toBe(document.body);
    await press(text.openFile);
    const name = () => screen.getByRole("heading", { level: 2 });
    expect(document.activeElement).toBe(name());
    expect(name().textContent).toBe("report.pdf");

    // Another document has another name.
    answers.choose_document = other;
    await press(text.openAnother);
    await press(text.confirmClose);
    expect(name().textContent).toBe(other.name);
    expect(document.activeElement).toBe(name());

    await press(text.close);
    await press(text.confirmClose);
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: text.openFile }),
    );
  },
);

test("leaves the focus on the language menu when a document opens", async () => {
  answers.open_dropped = other;
  render(
    <>
      <button>Language</button>
      <DocumentView text={strings.en} />
    </>,
  );
  const language = screen.getByRole("button", { name: "Language" });
  language.focus();
  await drop(1);
  expect(screen.getByRole("heading", { level: 2 }).textContent).toBe(
    other.name,
  );
  expect(document.activeElement).toBe(language);
});

test("keeps the focus on the page buttons at both ends", async () => {
  await openReport();
  for (const [name, end] of [
    ["Next page", "Page 2 of 2"],
    ["Previous page", "Page 1 of 2"],
  ]) {
    const button = screen.getByRole("button", { name });
    button.focus();
    expect(button.getAttribute("aria-disabled")).toBe("false");
    await press(name);
    expect(screen.getByText(end)).toBeDefined();
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(button);
    // It does nothing at the end.
    await press(name);
    expect(screen.getByText(end)).toBeDefined();
  }
});

test("the keyboard can reach the page image, which scrolls on its own", async () => {
  await openReport();
  const original = screen.getByRole("region", { name: "Original page" });
  expect(original.tabIndex).toBe(0);
});

test("closing the window twice asks once, and tells the backend each time", async () => {
  await openReport();
  await tryToCloseWindow();
  await tryToCloseWindow();
  expect(times("close_question_shown")).toBe(2);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await no();
  expect(times("close_window")).toBe(0);
  expect(screen.queryByRole("dialog")).toBeNull();

  // The app still asks after a "no".
  await tryToCloseWindow();
  await yes();
  expect(times("close_window")).toBeGreaterThan(0);
});

test("closing the window during another question opens nothing", async () => {
  answers.open_dropped = other;
  await openReport();
  await drop(1);
  await tryToCloseWindow();
  await yes();
  expect(times("open_dropped")).toBe(0);
  expect(times("close_window")).toBe(1);
});

test("a drop while the window closes opens nothing", async () => {
  answers.open_dropped = other;
  await openReport();
  await tryToCloseWindow();
  await drop(1);
  await yes();
  expect(times("open_dropped")).toBe(0);
  expect(times("close_window")).toBe(1);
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
  // The first file is open now, so the app asks before the next one replaces it.
  expect(isShown("Take 5 mg BID")).toBe(true);
  await yes();
  await act(async () => finish[3](latest));
  expect(await screen.findByText("Take 7 mg")).toBeDefined();
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
  expect(finish[2]).toBeUndefined();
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
