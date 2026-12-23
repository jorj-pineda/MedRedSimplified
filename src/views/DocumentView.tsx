import { useEffect, useEffectEvent, useState } from "react";
import {
  chooseDocument,
  closeDocument,
  onFileDrag,
  openDropped,
  type FileDrag,
  type OpenDocument,
  type OpenError,
} from "../backend";
import type { Strings } from "../strings";
import { PageView } from "./PageView";

type View =
  | { status: "empty" }
  | { status: "failed"; error: OpenError }
  | { status: "open"; document: OpenDocument; page: number };

export function DocumentView({ text }: { text: Strings }) {
  const [view, setView] = useState<View>({ status: "empty" });
  const [opening, setOpening] = useState(false);
  const [dragging, setDragging] = useState(false);

  async function open(request: () => Promise<OpenDocument | null>) {
    if (opening) return;
    setOpening(true);
    try {
      const document = await request();
      // The reader canceled the file picker, so nothing changes.
      if (document) setView({ status: "open", document, page: 0 });
    } catch (error) {
      const known = typeof error === "string" && error in text.errors;
      setView({
        status: "failed",
        error: known ? (error as OpenError) : "unreadable",
      });
    }
    setOpening(false);
  }

  const handleDrag = useEffectEvent((stage: FileDrag) => {
    setDragging(stage === "over");
    if (stage === "dropped") void open(openDropped);
  });
  useEffect(() => onFileDrag((stage) => handleDrag(stage)), []);

  function close() {
    setView({ status: "empty" });
    void closeDocument();
  }

  return (
    <main className={dragging ? "dragging" : undefined}>
      {view.status === "open" ? (
        <>
          <div className="toolbar">
            <h2>{view.document.name}</h2>
            <button
              disabled={opening}
              onClick={() => void open(chooseDocument)}
            >
              {text.openAnother}
            </button>
            <button disabled={opening} onClick={close}>
              {text.close}
            </button>
          </div>
          {view.document.pages.length > 1 && (
            <nav>
              <button
                disabled={view.page === 0}
                onClick={() => setView({ ...view, page: view.page - 1 })}
              >
                {text.previousPage}
              </button>
              <span role="status">
                {text.pageNumber(view.page + 1, view.document.pages.length)}
              </span>
              <button
                disabled={view.page === view.document.pages.length - 1}
                onClick={() => setView({ ...view, page: view.page + 1 })}
              >
                {text.nextPage}
              </button>
            </nav>
          )}
          <PageView
            key={`${view.document.id}-${view.page}`}
            document={view.document}
            index={view.page}
            text={text}
          />
        </>
      ) : (
        <div className="welcome">
          {view.status === "failed" && (
            <p role="alert">{text.errors[view.error]}</p>
          )}
          <p>{text.openPrompt}</p>
          <button disabled={opening} onClick={() => void open(chooseDocument)}>
            {opening ? text.opening : text.openFile}
          </button>
        </div>
      )}
    </main>
  );
}
