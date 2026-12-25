import { Fragment, useEffect, useEffectEvent, useRef, useState } from "react";
import {
  pageImage,
  type Box,
  type OpenDocument,
  type Page,
  type Value,
} from "../backend";
import type { Strings } from "../strings";

const unknownCharacter = "\uFFFD";
const checkBox = /[☐☑☒○◉]/;

type Props = { document: OpenDocument; index: number; text: Strings };

// Give this a new key for each page, so that an old image never stays beside new text, and a
// selected value never stays from another page.
export function PageView({ document, index, text }: Props) {
  const page = document.pages[index];
  const [selected, setSelected] = useState<Value>();
  const button = useRef<HTMLButtonElement>(null);

  function select(value: Value, from: HTMLButtonElement) {
    button.current = from;
    if (value === selected) clear();
    else setSelected(value);
  }

  function clear() {
    setSelected(undefined);
    // In one column, the mark on the page image scrolled the text out of view.
    button.current?.scrollIntoView({ block: "nearest" });
  }

  const handleKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key === "Escape" && selected) clear();
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => handleKey(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);

  return (
    <div className="page">
      <section className="original">
        <h3>{text.originalPage}</h3>
        <PageImage
          document={document.id}
          index={index}
          text={text}
          boxes={selected?.boxes}
        />
      </section>
      <section>
        <h3>{text.extractedText}</h3>
        {page.hasHiddenText && <p className="note">{text.hiddenText}</p>}
        {page.lines.length === 0 ? (
          <p className="note">{text.noText}</p>
        ) : (
          <>
            <Notes page={page} text={text} />
            {/* Source documents are in English, whatever language the app uses. */}
            <div className="lines" lang="en">
              {page.lines.map((line, number) => (
                <p key={number}>
                  {line.map((part, position) =>
                    part.value ? (
                      <ValueButton
                        key={position}
                        source={part.text}
                        value={part.value}
                        text={text}
                        isSelected={part.value === selected}
                        onSelect={select}
                      />
                    ) : (
                      <Fragment key={position}>{part.text}</Fragment>
                    ),
                  )}
                </p>
              ))}
            </div>
          </>
        )}
      </section>
    </div>
  );
}

function Notes({ page, text }: { page: Page; text: Strings }) {
  const parts = page.lines.flat();
  const values = parts.flatMap((part) => part.value ?? []);
  const has = (found: (value: Value) => boolean) => values.some(found);
  return (
    <>
      {parts.some((part) => checkBox.test(part.text)) && (
        <p className="note">{text.checkBoxes}</p>
      )}
      {has((value) => !value.explanation) && (
        <p className="note">{text.unclearNote}</p>
      )}
      {parts.some((part) => part.text.includes(unknownCharacter)) && (
        <p className="note">{text.unknownCharacter}</p>
      )}
      <p className="note">{text.compareWithPage}</p>
      <p className="note">{text.staysInEnglish}</p>
      {values.length > 0 && <p className="note">{text.selectValue}</p>}
    </>
  );
}

type ValueProps = {
  source: string;
  value: Value;
  text: Strings;
  isSelected: boolean;
  onSelect: (value: Value, from: HTMLButtonElement) => void;
};

function ValueButton({
  source,
  value,
  text,
  isSelected,
  onSelect,
}: ValueProps) {
  const explanation = value.explanation
    ? value.explanation[text.language]
    : text.unclear;
  return (
    <>
      <button
        type="button"
        className={`value ${value.explanation ? value.kind : "unclear"}`}
        aria-pressed={isSelected}
        onClick={(event) => onSelect(value, event.currentTarget)}
      >
        {source}
      </button>
      {explanation && (
        <span className="explanation" lang={text.language}>
          {` (${explanation})`}
        </span>
      )}
      {isSelected && value.boxes.length === 0 && (
        <span className="no-place" lang={text.language} role="status">
          {text.noPlace}
        </span>
      )}
    </>
  );
}

type ImageProps = {
  document: number;
  index: number;
  text: Strings;
  boxes?: Box[];
};

function PageImage({ document, index, text, boxes = [] }: ImageProps) {
  const [url, setUrl] = useState<string>();
  const [failed, setFailed] = useState(false);
  // Until the image has its size, a mark would scroll to the wrong place.
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let current = true;
    let created: string | undefined;
    pageImage(document, index).then(
      (image) => {
        if (!current) return;
        created = URL.createObjectURL(image);
        setUrl(created);
      },
      () => current && setFailed(true),
    );
    return () => {
      current = false;
      if (created) URL.revokeObjectURL(created);
    };
  }, [document, index]);

  if (failed) return <p role="alert">{text.pageImageFailed}</p>;
  if (!url) return <p role="status">{text.opening}</p>;
  return (
    <div className="sheet">
      <img src={url} alt={text.originalPage} onLoad={() => setLoaded(true)} />
      {loaded &&
        boxes.map((box, number) => (
          <Mark
            key={`${box.left} ${box.top}`}
            box={box}
            isFirst={number === 0}
          />
        ))}
    </div>
  );
}

function Mark({ box, isFirst }: { box: Box; isFirst: boolean }) {
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (isFirst) element.current?.scrollIntoView({ block: "center" });
  }, [isFirst]);
  const percent = (fraction: number) => `${fraction * 100}%`;
  return (
    <div
      ref={element}
      className="mark"
      style={{
        left: percent(box.left),
        top: percent(box.top),
        width: percent(box.width),
        height: percent(box.height),
      }}
    />
  );
}
