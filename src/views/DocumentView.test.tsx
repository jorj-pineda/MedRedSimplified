// @vitest-environment jsdom
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { OpenError } from "../backend";
import { strings } from "../strings";
import { DocumentView } from "./DocumentView";

const page = (...lines: string[]) => ({ lines, hasHiddenText: false });
const report = {
  id: 1,
  name: "report.pdf",
  pages: [page("Take 5 mg BID", "Return 03/04/2026"), page("Glucose 98 mg/dL")],
};

// Each command returns its value, or rejects when the value is an Error.
let answers: Record<string, unknown>;
let calls: [string, unknown][];

beforeEach(() => {
  answers = { choose_document: report, page_image: new ArrayBuffer(8) };
  calls = [];
  mockIPC(
    (command, payload) => {
      calls.push([command, payload]);
      const answer = answers[command];
      if (answer instanceof Error) throw answer.message;
      return answer;
    },
    { shouldMockEvents: true },
  );
  URL.createObjectURL = vi.fn(() => "blob:page");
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

test("says that the text is still in English only when the app is in Spanish", async () => {
  const note = /todavía no puede traducirlo/;
  const view = render(<DocumentView text={strings.es} />);
  click(strings.es.openFile);
  expect(await screen.findByText(note)).toBeDefined();
  view.rerender(<DocumentView text={strings.en} />);
  expect(screen.getByText("Take 5 mg BID")).toBeDefined();
  expect(screen.queryByText(note)).toBeNull();
});

test("moves between pages and changes the text and image together", async () => {
  render(<DocumentView text={strings.en} />);
  click("Choose a PDF");
  await screen.findByAltText("Original page");

  answers.page_image = new Promise(() => {});
  click("Next page");
  expect(screen.getByText("Glucose 98 mg/dL")).toBeDefined();
  expect(screen.queryByText("Take 5 mg BID")).toBeNull();
  expect(screen.queryByAltText("Original page")).toBeNull();
  expect(calls).toContainEqual(["page_image", { document: 1, page: 1 }]);
  expect(screen.getByText("Page 2 of 2")).toBeDefined();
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
  await act(async () => {});
  await act(() => emit("file-drag", "over"));
  expect(container.querySelector(".dragging")).not.toBeNull();
  await act(() => emit("file-drag", "dropped"));
  expect(await screen.findByText("Take 5 mg BID")).toBeDefined();
  expect(container.querySelector(".dragging")).toBeNull();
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
      { lines: ["Take 5 mg"], hasHiddenText: true },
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
