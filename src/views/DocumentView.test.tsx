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
import type { FileDrag, OpenError } from "../backend";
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

test("says that the text is still in English only when the app is in Spanish", async () => {
  const note = /todavía no puede traducirlo/;
  const view = render(<DocumentView text={strings.es} />);
  click(strings.es.openFile);
  expect(await screen.findByText(note)).toBeDefined();
  view.rerender(<DocumentView text={strings.en} />);
  expect(screen.getByText("Take 5 mg BID")).toBeDefined();
  expect(screen.queryByText(note)).toBeNull();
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
