import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  chooseDocument,
  closeDocument,
  closeWindow,
  onFileDrag,
  onWindowClose,
  openDropped,
  type FileDrag,
  type OpenDocument,
  type OpenError,
  type Page,
} from "../backend";
import type { Strings } from "../strings";
import { CloseDialog } from "./CloseDialog";
import { PageView } from "./PageView";

type Request = () => Promise<OpenDocument | "closed" | "canceled">;

const choose: Request = async () => (await chooseDocument()) ?? "canceled";
const close: Request = async () => {
  await closeDocument();
  return "closed";
};

export function DocumentView({ text }: { text: Strings }) {
  const [open, setOpen] = useState<{ document: OpenDocument; page: number }>();
  const [error, setError] = useState<OpenError>();
  const [opening, setOpening] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [asking, setAsking] = useState(false);

  const busy = useRef(false);
  // The latest drop that arrived during a question or while another document was opening.
  const waitingDrop = useRef<number>(undefined);
  // Everything that waits for the answer to the one question on the screen.
  const waitingForAnswer = useRef<((discard: boolean) => void)[]>([]);
  // The question is about the whole window, so a "yes" must not open another document.
  const closingWindow = useRef(false);

  function mayDiscard(): Promise<boolean> {
    setAsking(true);
    return new Promise((resolve) => waitingForAnswer.current.push(resolve));
  }

  function answer(discard: boolean) {
    setAsking(false);
    for (const resolve of waitingForAnswer.current.splice(0)) resolve(discard);
  }

  // Opens another document or closes this one. Asks first if that discards a document.
  async function change(request: Request) {
    if (busy.current) return;
    busy.current = true;
    let isOpen = open !== undefined;
    let next: Request | undefined = request;
    while (next) {
      if (isOpen && !(await mayDiscard())) {
        waitingDrop.current = undefined;
        break;
      }
      if (closingWindow.current) break;
      // A file that arrived during the question is what the reader wants now.
      next = takeWaitingDrop() ?? next;
      setOpening(true);
      isOpen = await show(next, isOpen);
      next = takeWaitingDrop();
    }
    busy.current = false;
    setOpening(false);
  }

  // The buttons are never `disabled`, because that would lose the focus, and `change` ignores a
  // press while it is busy. Safari does not focus a button that the reader clicks.
  function press(button: HTMLButtonElement, request: Request) {
    button.focus();
    void change(request);
  }

  function takeWaitingDrop(): Request | undefined {
    const drop = waitingDrop.current;
    waitingDrop.current = undefined;
    return drop === undefined ? undefined : () => openDropped(drop);
  }

  // Returns whether a document is open now. If the new file fails, the old document stays.
  async function show(request: Request, wasOpen: boolean): Promise<boolean> {
    setError(undefined);
    try {
      const result = await request();
      if (result === "canceled") return wasOpen;
      setOpen(result === "closed" ? undefined : { document: result, page: 0 });
      return result !== "closed";
    } catch (error) {
      const known = typeof error === "string" && error in text.errors;
      setError(known ? (error as OpenError) : "unreadable");
      return wasOpen;
    }
  }

  const handleDrag = useEffectEvent((drag: FileDrag) => {
    setDragging(drag.stage === "over");
    if (drag.stage !== "dropped") return;
    if (busy.current) waitingDrop.current = drag.drop;
    else void change(() => openDropped(drag.drop));
  });
  useEffect(() => onFileDrag((drag) => handleDrag(drag)), []);

  const handleWindowClose = useEffectEvent(async () => {
    if (open) {
      closingWindow.current = true;
      closingWindow.current = await mayDiscard();
      if (!closingWindow.current) return;
    }
    await closeWindow();
  });
  useEffect(() => onWindowClose(() => void handleWindowClose()), []);

  return (
    <main className={dragging ? "dragging" : undefined}>
      <CloseDialog isOpen={asking} text={text} onAnswer={answer} />
      {open ? (
        <>
          {error && (
            <p className="note" role="alert">
              {text.stillOpen} {text.errors[error]}
            </p>
          )}
          <div className="toolbar">
            <h2>{open.document.name}</h2>
            <button
              aria-disabled={opening}
              onClick={(event) => press(event.currentTarget, choose)}
            >
              {text.openAnother}
            </button>
            <button
              aria-disabled={opening}
              onClick={(event) => press(event.currentTarget, close)}
            >
              {text.close}
            </button>
          </div>
          <UnreadPages pages={open.document.pages} text={text} />
          {open.document.pages.length > 1 && (
            <nav>
              <button
                disabled={open.page === 0}
                onClick={() => setOpen({ ...open, page: open.page - 1 })}
              >
                {text.previousPage}
              </button>
              <span role="status">
                {text.pageNumber(open.page + 1, open.document.pages.length)}
              </span>
              <button
                disabled={open.page === open.document.pages.length - 1}
                onClick={() => setOpen({ ...open, page: open.page + 1 })}
              >
                {text.nextPage}
              </button>
            </nav>
          )}
          <PageView
            key={`${open.document.id}-${open.page}`}
            document={open.document}
            index={open.page}
            text={text}
          />
        </>
      ) : (
        <div className="welcome">
          {error && <p role="alert">{text.errors[error]}</p>}
          <p>{text.openPrompt}</p>
          <button
            aria-disabled={opening}
            onClick={(event) => press(event.currentTarget, choose)}
          >
            {opening ? text.opening : text.openFile}
          </button>
        </div>
      )}
    </main>
  );
}

function UnreadPages({ pages, text }: { pages: Page[]; text: Strings }) {
  const whole = pageNumbers(pages, (page) => page.isUnread);
  const partly = pageNumbers(pages, (page) => page.unreadAreas.length > 0);
  if (!whole && !partly) return null;
  return (
    <div className="note">
      {whole && <p>{text.unreadPages(whole)}</p>}
      {partly && <p>{text.pagesWithUnreadAreas(partly)}</p>}
    </div>
  );
}

// Writes the numbers of the matching pages, such as "1, 3–5".
function pageNumbers(pages: Page[], matches: (page: Page) => boolean): string {
  const ranges: { first: number; last: number }[] = [];
  pages.forEach((page, index) => {
    if (!matches(page)) return;
    const range = ranges.at(-1);
    if (range?.last === index) range.last = index + 1;
    else ranges.push({ first: index + 1, last: index + 1 });
  });
  return ranges
    .map(({ first, last }) => (first === last ? first : `${first}–${last}`))
    .join(", ");
}
