import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  chooseDocument,
  closeDocument,
  closeWindow,
  onFileDrag,
  onWindowClose,
  openDropped,
  showDocument,
  stopOpening,
  type FileDrag,
  type OpenDocument,
  type OpenError,
  type Page,
} from "../backend";
import type { Strings } from "../strings";
import { CloseDialog } from "./CloseDialog";
import { Licenses } from "./Licenses";
import { PageView } from "./PageView";
import { hasUnknownCharacter } from "./unknownCharacter";

type Request = () => Promise<OpenDocument | "closed" | "canceled">;

const choose: Request = async () => (await chooseDocument()) ?? "canceled";
const openDrop =
  (drop: number): Request =>
  async () =>
    (await openDropped(drop)) ?? "canceled";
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

  const openButton = useRef<HTMLButtonElement>(null);
  const documentName = useRef<HTMLHeadingElement>(null);
  const busy = useRef(false);
  const stopped = useRef(false);
  // Ends the wait for a document that the reader stopped.
  const endOpening = useRef<() => void>(undefined);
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
      // The file before this one may have failed.
      setOpening(false);
      if (isOpen && !(await mayDiscard())) {
        waitingDrop.current = undefined;
        break;
      }
      if (closingWindow.current) break;
      // A file that arrived during the question is what the reader wants now.
      next = takeWaitingDrop() ?? next;
      setOpening(next !== close);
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

  // A file that arrived after the one that opens now must not open either.
  function stop() {
    if (stopped.current) return;
    stopped.current = true;
    waitingDrop.current = undefined;
    // The button that the reader pressed disappears.
    openButton.current?.focus();
    void stopOpening().finally(endOpening.current);
  }

  function takeWaitingDrop(): Request | undefined {
    const drop = waitingDrop.current;
    waitingDrop.current = undefined;
    return drop === undefined ? undefined : openDrop(drop);
  }

  // Returns whether a document is open now. If the new file fails, the old document stays.
  async function show(request: Request, wasOpen: boolean): Promise<boolean> {
    setError(undefined);
    stopped.current = false;
    const stop = new Promise<"canceled">((resolve) => {
      endOpening.current = () => resolve("canceled");
    });
    try {
      // On Windows, the backend answers only when it has read the whole file.
      const result = await Promise.race([request(), stop]);
      // The next file must not start to open before the backend knows about the stop.
      if (stopped.current) await stop;
      if (stopped.current || result === "canceled") return wasOpen;
      if (result !== "closed") {
        // From here on, the reader can no longer stop it.
        setOpening(false);
        await showDocument(result.id);
      }
      setOpen(result === "closed" ? undefined : { document: result, page: 0 });
      return result !== "closed";
    } catch (error) {
      if (stopped.current) {
        await stop;
        return wasOpen;
      }
      const known = typeof error === "string" && error in text.errors;
      setError(known ? (error as OpenError) : "unreadable");
      return wasOpen;
    }
  }

  // The button that the reader pressed can disappear, and the focus with it. From the name of the
  // document, a screen reader says what is open now. A reader who went on to the language menu
  // during the opening stays there.
  const shown = open?.document.id;
  const lastShown = useRef(shown);
  const view = useRef<HTMLElement>(null);
  useEffect(() => {
    if (shown === lastShown.current) return;
    lastShown.current = shown;
    const focused = document.activeElement;
    if (focused !== document.body && !view.current?.contains(focused)) return;
    (documentName.current ?? openButton.current)?.focus();
  }, [shown]);

  function turnTo(page: number) {
    if (open?.document.pages[page]) setOpen({ ...open, page });
  }

  const handleDrag = useEffectEvent((drag: FileDrag) => {
    setDragging(drag.stage === "over");
    if (drag.stage !== "dropped") return;
    if (busy.current) waitingDrop.current = drag.drop;
    else void change(openDrop(drag.drop));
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
    <main ref={view} className={dragging ? "dragging" : undefined}>
      <CloseDialog isOpen={asking} text={text} onAnswer={answer} />
      {open ? (
        <>
          {error && (
            <p className="note" role="alert">
              {text.stillOpen} {text.errors[error]}
            </p>
          )}
          <div className="toolbar">
            <h2 ref={documentName} tabIndex={-1}>
              {open.document.name}
            </h2>
            <button
              ref={openButton}
              aria-disabled={opening}
              onClick={(event) => press(event.currentTarget, choose)}
            >
              {text.openAnother}
            </button>
            {opening && <button onClick={stop}>{text.stopOpening}</button>}
            <button
              aria-disabled={opening}
              onClick={(event) => press(event.currentTarget, close)}
            >
              {text.close}
            </button>
            <span role="status">{opening && text.opening}</span>
          </div>
          <UnreadPages pages={open.document.pages} text={text} />
          {open.document.pages.length > 1 && (
            <nav>
              <button
                aria-disabled={open.page === 0}
                onClick={() => turnTo(open.page - 1)}
              >
                {text.previousPage}
              </button>
              <span role="status">
                {text.pageNumber(open.page + 1, open.document.pages.length)}
              </span>
              <button
                aria-disabled={open.page === open.document.pages.length - 1}
                onClick={() => turnTo(open.page + 1)}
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
            ref={openButton}
            aria-disabled={opening}
            onClick={(event) => press(event.currentTarget, choose)}
          >
            {opening ? text.opening : text.openFile}
          </button>
          {opening && <button onClick={stop}>{text.stopOpening}</button>}
          <Licenses title={text.licenses} />
        </div>
      )}
    </main>
  );
}

function UnreadPages({ pages, text }: { pages: Page[]; text: Strings }) {
  // The notes on the only page already say it.
  if (pages.length === 1) return null;
  const whole = pageNumbers(pages, (page) => page.isUnread);
  const partly = pageNumbers(
    pages,
    (page) =>
      !page.isUnread &&
      (page.unread.length > page.unordered || hasUnknownCharacter(page)),
  );
  const unordered = pageNumbers(
    pages,
    (page) => !page.isUnread && page.unordered > 0,
  );
  if (!whole && !partly && !unordered) return null;
  return (
    <div className="note">
      {whole && <p>{text.unreadPages(whole)}</p>}
      {unordered && <p>{text.pagesWithUnorderedAreas(unordered)}</p>}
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
