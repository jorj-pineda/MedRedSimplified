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
import type {
  FileDrag,
  ModelProblem,
  Page,
  Part,
  SpanishPart,
  TranslationProgress,
} from "../backend";
import { strings, type TranslationStrings } from "../strings";
import { DocumentView } from "./DocumentView";

const es = strings.es;
const words = es.translation as TranslationStrings;

const plain = (text: string): Part => ({ text, value: null });
const poBid: Part = {
  text: "PO BID",
  value: {
    kind: "term",
    explanation: {
      en: "by mouth, twice a day",
      es: "por la boca, dos veces al día",
    },
    boxes: [{ left: 0.1, top: 0.2, width: 0.3, height: 0.05 }],
  },
};
const nothingUnread = {
  unread: [],
  isUnread: false,
  unreadLines: [],
  mixedLines: [],
};
const page = (...lines: string[]): Page => ({
  lines: lines.map((line) => [plain(line)]),
  segments: lines.map((_, start) => ({ start, end: start + 1 })),
  hasHiddenText: false,
  ...nothingUnread,
});
const first: Page = {
  lines: [
    [plain("Take 1/2 tablet (12.5 mg) "), poBid],
    [plain("until 03/16/2026.")],
    [plain("Rest.")],
  ],
  segments: [
    { start: 0, end: 2 },
    { start: 2, end: 3 },
  ],
  hasHiddenText: false,
  ...nothingUnread,
};
const report = {
  id: 1,
  name: "report.pdf",
  pages: [first, page("Do not drive."), page()],
};
const other = { id: 2, name: "other.pdf", pages: [page("Walk.")] };

const text = (text: string): SpanishPart => ({
  text,
  isSource: false,
  explanation: null,
});
const source = (text: string, explanation?: string): SpanishPart => ({
  text,
  isSource: true,
  explanation: explanation ?? null,
});
const spanish = [
  text("Tome "),
  source("1/2"),
  text(" tableta ("),
  source("12.5 mg"),
  text(") "),
  source("PO BID", "por la boca, dos veces al día"),
  text(" hasta el "),
  source("03/16/2026", "mes/día/año"),
  text("."),
];

type Request = {
  document: number;
  page: number;
  channel: Channel<TranslationProgress>;
};
let requests: Request[];
let stopped: number[];
let commands: string[];
let chosen: boolean;
let opened: typeof report;
let drags: Channel<FileDrag>;
let windowClose: Channel<null>;

beforeEach(() => {
  requests = [];
  stopped = [];
  commands = [];
  chosen = true;
  opened = report;
  mockIPC((command, payload) => {
    commands.push(command);
    if (command === "translate_page") requests.push(payload as Request);
    if (command === "stop_translation") {
      stopped.push((payload as { request: number }).request);
    }
    if (command === "watch_file_drags") {
      drags = (payload as { channel: Channel<FileDrag> }).channel;
    }
    if (command === "watch_window_close") {
      windowClose = (payload as { channel: Channel<null> }).channel;
    }
    if (command === "choose_document") return opened;
    if (command === "open_dropped") return other;
    if (command === "choose_model") return chosen;
    if (command === "page_image") return new ArrayBuffer(8);
  });
  URL.createObjectURL = vi.fn(() => "blob:1");
  URL.revokeObjectURL = vi.fn();
  Element.prototype.scrollIntoView = vi.fn();
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});

afterEach(cleanup);

const press = (name: string) =>
  act(async () => void fireEvent.click(screen.getByRole("button", { name })));

async function openReport(language: "en" | "es" = "es") {
  const view = render(<DocumentView text={strings[language]} />);
  await press(strings[language].openFile);
  return view;
}

// The page number and the page image have a status too, but nothing moves focus to them.
const statusLine = () => {
  const lines = screen.getAllByRole("status");
  return lines.find((line) => line.hasAttribute("tabindex"))!;
};

const send = (request: Request, ...news: TranslationProgress[]) =>
  act(() => news.forEach((progress) => request.channel.onmessage(progress)));

const shown = (selector: string) =>
  [...document.querySelectorAll(selector)].map((found) => found.textContent);
const englishLines = [
  "Take 1/2 tablet (12.5 mg) PO BID (por la boca, dos veces al día)",
  "until 03/16/2026.",
  "Rest.",
];

test("shows the Spanish below the English lines of each segment", async () => {
  await openReport();
  expect(requests).toMatchObject([{ document: 1, page: 0 }]);
  expect(statusLine().textContent).toBe(words.preparing);
  send(requests[0], { stage: "loadingModel" });
  expect(shown(".lines p")).toEqual(englishLines);
  expect(screen.getByText(es.staysInEnglish)).toBeDefined();

  send(
    requests[0],
    { stage: "translating" },
    { stage: "translated", segment: 0, spanish },
  );
  const translated =
    "Tome 1/2 tableta (12.5 mg) PO BID (por la boca, dos veces al día) hasta el 03/16/2026 (mes/día/año).";
  const [one, two] = document.querySelectorAll(".segment");
  expect([...one.children].map((line) => line.textContent)).toEqual([
    englishLines[0],
    englishLines[1],
    translated,
  ]);
  expect(one.lastElementChild?.getAttribute("lang")).toBe("es");
  // A screen reader must not read the English values with a Spanish voice.
  const values = one.lastElementChild!.querySelectorAll("[lang=en]");
  expect([...values].map((value) => value.textContent)).toEqual([
    "1/2",
    "12.5 mg",
    "PO BID",
    "03/16/2026",
  ]);
  expect(two.textContent).toBe("Rest.");
  const name = words.progress(1, 2);
  expect(screen.getByRole("progressbar", { name })).toBeDefined();

  send(requests[0], { stage: "keptOriginal", segment: 1 });
  expect(two.textContent).toBe(`Rest. ${words.notTranslated}`);
  expect(statusLine().textContent).toBe(words.done);
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("keeps the value buttons, the selection and the focus while translations arrive", async () => {
  await openReport();
  const button = screen.getByRole("button", { name: "PO BID" });
  button.focus();
  await press("PO BID");
  send(
    requests[0],
    { stage: "loadingModel" },
    { stage: "translating" },
    { stage: "translated", segment: 0, spanish },
    { stage: "keptOriginal", segment: 1 },
  );
  expect(document.activeElement).toBe(button);
  expect(button.getAttribute("aria-pressed")).toBe("true");
});

test("says what is in English and what a computer translated", async () => {
  await openReport();
  const isOpen = (note: string) => {
    const found = screen.queryByText(note);
    return found !== null && found.closest("details") === null;
  };
  const isShown = (note: string) => screen.queryByText(note) !== null;
  for (const stage of ["noModel", "loadingModel", "translating"] as const) {
    send(requests[0], { stage });
    expect(isOpen(es.staysInEnglish)).toBe(true);
    expect(isShown(es.onlyExplanations)).toBe(true);
    expect(isShown(words.madeByComputer)).toBe(false);
  }
  send(requests[0], { stage: "translated", segment: 0, spanish });
  expect(isOpen(words.madeByComputer)).toBe(true);
  expect(isShown(es.staysInEnglish)).toBe(false);
  expect(isShown(es.onlyExplanations)).toBe(false);
  expect(isShown(words.onlyExplanationsInEnglish)).toBe(true);
  expect(isShown(words.partsInEnglish)).toBe(false);
});

test("one note says that some parts stay in English", async () => {
  const lines = ["Rest.", "Glucose 104", "Sodium 139", "Calcium 9.2"];
  opened = { ...report, pages: [page(...lines)] };
  await openReport();
  const [request] = requests;
  const kept = (segment: number) =>
    ({ stage: "keptOriginal", segment }) as const;
  send(
    request,
    { stage: "translating" },
    { stage: "translated", segment: 0, spanish: [text("Descanse.")] },
  );
  expect(screen.queryByText(words.partsInEnglish)).toBeNull();
  send(request, kept(1), kept(2), kept(3));
  expect(screen.getAllByText(words.partsInEnglish)).toHaveLength(1);
});

test("does not speak of a translation when every part stays in English", async () => {
  await openReport();
  send(
    requests[0],
    { stage: "translating" },
    { stage: "keptOriginal", segment: 0 },
    { stage: "keptOriginal", segment: 1 },
  );
  expect(statusLine().textContent).toBe(words.nothingTranslated);
  expect(screen.getByText(es.staysInEnglish)).toBeDefined();
  expect(screen.queryByText(words.madeByComputer)).toBeNull();
  expect(shown(".kept")).toHaveLength(2);
});

test("announces every stage in the same element", async () => {
  await openReport();
  const line = statusLine();
  const stages: [TranslationProgress, string][] = [
    [{ stage: "noModel" }, words.noModel],
    [{ stage: "loadingModel" }, words.loadingModel],
    [
      { stage: "modelFailed", problem: "cannotLoad" },
      words.problems.cannotLoad,
    ],
    [{ stage: "translating" }, words.translating],
  ];
  for (const [progress, message] of stages) {
    send(requests[0], progress);
    expect(line.isConnected).toBe(true);
    expect(line.textContent).toBe(message);
  }
});

test("never shows a late translation beside another page", async () => {
  await openReport();
  send(requests[0], { stage: "translating" });
  await press(es.nextPage);
  expect(stopped).toEqual([requests[0].channel.id]);
  expect(requests[1]).toMatchObject({ document: 1, page: 1 });

  send(requests[1], { stage: "translating" });
  send(requests[0], { stage: "translated", segment: 0, spanish });
  expect(shown(".spanish")).toEqual([]);
  expect(shown(".lines p")).toEqual(["Do not drive."]);

  // A page without text has nothing to translate.
  await press(es.nextPage);
  expect(requests).toHaveLength(2);
  expect(screen.queryByText(words.preparing)).toBeNull();
});

test("stops in English, and starts again in Spanish", async () => {
  const view = await openReport();
  send(
    requests[0],
    { stage: "translating" },
    { stage: "translated", segment: 0, spanish },
  );
  await press("PO BID");
  view.rerender(<DocumentView text={strings.en} />);
  expect(stopped).toEqual([requests[0].channel.id]);
  expect(shown(".spanish")).toEqual([]);
  expect(shown(".translation")).toEqual([]);
  expect(screen.getByText(strings.en.staysInEnglish)).toBeDefined();
  expect(screen.getAllByRole("button", { pressed: true })).toHaveLength(1);

  view.rerender(<DocumentView text={strings.es} />);
  expect(requests).toHaveLength(2);
  expect(statusLine().textContent).toBe(words.preparing);
  expect(shown(".spanish")).toEqual([]);
});

test("stops when the document closes, but only after a yes", async () => {
  await openReport();
  send(requests[0], { stage: "translating" });
  await press(es.close);
  expect(stopped).toEqual([]);
  // The translation goes on during the question.
  send(requests[0], { stage: "translated", segment: 0, spanish });
  await press(es.keepOpen);
  expect(shown(".spanish")).toHaveLength(1);

  await press(es.close);
  await press(es.confirmClose);
  expect(stopped).toEqual([requests[0].channel.id]);
  expect(commands).toContain("close_document");
});

test("translates the document that replaces another one", async () => {
  await openReport();
  send(requests[0], { stage: "translating" });
  await act(async () => drags.onmessage({ stage: "dropped", drop: 1 }));
  expect(stopped).toEqual([]);
  await press(es.confirmClose);
  expect(stopped).toEqual([requests[0].channel.id]);
  expect(requests[1]).toMatchObject({ document: 2, page: 0 });
  send(requests[0], { stage: "translated", segment: 0, spanish });
  expect(shown(".lines p")).toEqual(["Walk."]);
});

test.each(["loadingModel", "translating"] as const)(
  "asks before the window closes during the stage %s",
  async (stage) => {
    await openReport();
    send(requests[0], { stage });
    await act(async () => windowClose.onmessage(null));
    expect(screen.getByRole("dialog").textContent).toContain(es.closeQuestion);
    expect(commands).toContain("close_question_shown");
    expect(commands).not.toContain("close_window");
    await press(es.confirmClose);
    expect(commands).toContain("close_window");
  },
);

test("asks for the model file and starts when the reader chooses one", async () => {
  await openReport();
  send(requests[0], { stage: "noModel" });
  expect(statusLine().textContent).toBe(words.noModel);
  expect(screen.getByText(words.whichModel)).toBeDefined();
  // The reader without a model stays as it is.
  expect(shown(".lines p")).toEqual(englishLines);
  expect(shown(".kept")).toEqual([]);
  expect(screen.getByText(es.staysInEnglish)).toBeDefined();

  // The reader canceled, so focus stays on the button.
  chosen = false;
  const button = screen.getByRole("button", { name: words.chooseModel });
  button.focus();
  await press(words.chooseModel);
  expect(requests).toHaveLength(1);
  expect(document.activeElement).toBe(button);

  chosen = true;
  await press(words.chooseModel);
  expect(document.activeElement).toBe(statusLine());
  expect(requests).toHaveLength(2);
  expect(statusLine().textContent).toBe(words.preparing);
});

test.each(Object.keys(words.problems) as ModelProblem[])(
  "explains the model problem %s and offers another try",
  async (problem) => {
    await openReport();
    send(requests[0], { stage: "modelFailed", problem });
    expect(statusLine().textContent).toBe(words.problems[problem]);
    const another = { name: words.chooseAnotherModel };
    expect(screen.getByRole("button", another)).toBeDefined();
    screen.getByRole("button", { name: words.tryAgain }).focus();
    await press(words.tryAgain);
    expect(requests).toHaveLength(2);
    expect(document.activeElement).toBe(statusLine());
  },
);

test("never translates in English", async () => {
  await openReport("en");
  await press(strings.en.nextPage);
  await press(strings.en.previousPage);
  expect(shown(".lines p")[2]).toBe("Rest.");
  expect(requests).toEqual([]);
  expect(shown(".translation")).toEqual([]);
});

test("shows each item of a list on its own line", async () => {
  const list: Page = {
    ...page("Do not:", "• Drive", "• Swim for", "30 days", "Rest."),
    segments: [
      { start: 0, end: 4 },
      { start: 4, end: 5 },
    ],
  };
  opened = { ...report, pages: [list] };
  await openReport();
  const translated = [
    text("No: • Conduzca • Nade durante "),
    source("30 days", "30 días"),
    text(" • Corra"),
  ];
  send(
    requests[0],
    { stage: "translating" },
    { stage: "translated", segment: 0, spanish: translated },
  );
  expect(shown(".spanish")).toEqual([
    "No:\n• Conduzca\n• Nade durante 30 days (30 días)\n• Corra",
  ]);
});

test("marks each item of a list that stays in English", async () => {
  const list: Page = {
    ...page("Do not:", "• Drive", "• Swim for", "30 days"),
    segments: [{ start: 0, end: 4 }],
  };
  opened = { ...report, pages: [list] };
  await openReport();
  send(
    requests[0],
    { stage: "translating" },
    { stage: "keptOriginal", segment: 0 },
  );
  const lines = [...document.querySelectorAll(".segment p")];
  expect(lines.map((line) => line.querySelector(".kept") !== null)).toEqual([
    true,
    true,
    false,
    true,
  ]);
});
