import {
  Fragment,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";
import {
  pageImage,
  type Box,
  type OpenDocument,
  type Page,
  type Part,
  type SpanishPart,
  type Value,
} from "../backend";
import type { Strings } from "../strings";
import { TranslationStatus } from "./TranslationStatus";
import { useTranslation, type Translation } from "./useTranslation";

const unknownCharacter = "\uFFFD";
// Also "[x]", "( )" and "___" in typed forms, and the characters that each font can draw in its own
// way, such as the boxes in Wingdings. The app keeps lines with the same marks in English. See
// `cannot_stand_alone` in `src-tauri/src/segments.rs`.
const checkBox =
  /[☐☑☒○◉□■✓✔❏❑▢⬜✅✗✘❌❐❒◯◻◼◽◾⬛☓✕✖⊠⊡\uE000-\uF8FF]|\[\s*[xX]?\s*\]|\(\s*[xX]?\s*\)|_\s*[xX]?\s*_/;

type Props = { document: OpenDocument; index: number; text: Strings };

// Give this a new key for each page, so that an old image never stays beside new text, and a
// selected value never stays from another page.
export function PageView({ document, index, text }: Props) {
  const page = document.pages[index];
  const [selected, setSelected] = useState<Value>();
  const [imageFailed, setImageFailed] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const originalTitle = useId();
  const words = text.translation;
  const canTranslate = words !== null && page.lines.length > 0;
  const [translation, tryAgain] = useTranslation(document, index, canTranslate);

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
    // Escape in a dialog only closes the dialog.
    const inDialog = window.document.querySelector("dialog[open]");
    if (event.key === "Escape" && selected && !inDialog) clear();
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => handleKey(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);

  const line = (parts: Part[]) =>
    parts.map((part, position) =>
      part.value ? (
        <ValueButton
          key={position}
          source={part.text}
          value={part.value}
          text={text}
          isSelected={part.value === selected}
          hasPlace={part.value.boxes.length > 0 && !imageFailed}
          onSelect={select}
        />
      ) : (
        <Fragment key={position}>{part.text}</Fragment>
      ),
    );

  return (
    <div className="page">
      {/* It can scroll on its own, so the arrow keys must reach it. */}
      <section
        className="original"
        aria-labelledby={originalTitle}
        tabIndex={0}
      >
        <h3 id={originalTitle}>{text.originalPage}</h3>
        <PageImage
          document={document.id}
          index={index}
          text={text}
          boxes={selected?.boxes}
          // The note about a page without text already sends the reader to the whole page.
          unread={page.lines.length > 0 ? page.unread : []}
          failed={imageFailed}
          onFail={() => setImageFailed(true)}
        />
      </section>
      <section>
        <h3>{text.extractedText}</h3>
        {page.lines.length === 0 ? (
          <>
            {page.hasHiddenText && <p className="note">{text.hiddenText}</p>}
            <p className="note">{text.noText}</p>
          </>
        ) : (
          <>
            <Notes
              page={page}
              text={text}
              imageFailed={imageFailed}
              translation={translation}
            />
            {words && (
              <TranslationStatus
                translation={translation}
                count={page.segments.length}
                words={words}
                onTryAgain={tryAgain}
              />
            )}
            {/* Source documents are in English, whatever language the app uses. */}
            <div className="lines" lang="en">
              {page.segments.map(({ start, end }, segment) => {
                const spanish = translation.results[segment];
                return (
                  <div key={segment} className="segment">
                    {page.lines.slice(start, end).map((parts, number) => (
                      <p key={number}>
                        {line(parts)}
                        {spanish === null &&
                          (start + number === end - 1 ||
                            startsItem(page.lines[start + number + 1])) && (
                            <span className="kept" lang={text.language}>
                              {` ${words?.notTranslated}`}
                            </span>
                          )}
                        {page.unreadLines.includes(start + number) && (
                          <span className="line-note" lang={text.language}>
                            {text.unreadLine}
                          </span>
                        )}
                        {page.mixedLines.includes(start + number) && (
                          <span className="line-note" lang={text.language}>
                            {text.mixedLine}
                          </span>
                        )}
                      </p>
                    ))}
                    {spanish && (
                      <Spanish parts={spanish} language={text.language} />
                    )}
                  </div>
                );
              })}
            </div>
          </>
        )}
      </section>
    </div>
  );
}

function withItemsOnOwnLines(text: string, isFirst: boolean) {
  const lines = text.replace(/ *•/g, "\n•");
  return isFirst ? lines.trimStart() : lines;
}

function startsItem(line: Part[]) {
  return line[0]?.text.startsWith("•");
}

type SpanishProps = { parts: SpanishPart[]; language: string };

function Spanish({ parts, language }: SpanishProps) {
  return (
    <p className="spanish" lang={language}>
      {parts.map((part, number) => (
        <Fragment key={number}>
          {part.isSource ? (
            <span className="source" lang="en">
              {part.text}
            </span>
          ) : (
            // Each item of a list goes on its own line. See `.spanish` in the styles.
            withItemsOnOwnLines(part.text, number === 0)
          )}
          {part.explanation && ` (${part.explanation})`}
        </Fragment>
      ))}
    </p>
  );
}

type NotesProps = {
  page: Page;
  text: Strings;
  imageFailed: boolean;
  translation: Translation;
};

function Notes({ page, text, imageFailed, translation }: NotesProps) {
  const results = Object.values(translation.results);
  const kept = results.filter((spanish) => spanish === null).length;
  // The other notes are true until the first translation is on the page.
  const words = kept < results.length ? text.translation : null;
  const lines = page.lines.map((line) =>
    line.map((part) => part.text).join(""),
  );
  const values = page.lines.flat().flatMap((part) => part.value ?? []);
  const hasPlaces =
    !imageFailed && values.some((value) => value.boxes.length > 0);

  // These can change what the reader should do, so they are never behind "More about this page".
  const warnings = [
    lines.some((line) => checkBox.test(line)) && text.checkBoxes,
    values.some((value) => !value.explanation) && text.unclearNote,
    lines.some((line) => line.includes(unknownCharacter)) &&
      text.unknownCharacter,
    page.hasHiddenText && text.hiddenText,
    page.isUnread && text.unreadPage,
    page.unread.length > 0 &&
      [text.unreadAreas, !imageFailed && text.unreadAreasMarked]
        .filter(Boolean)
        .join(" "),
    values.length > 0 && !hasPlaces && text.noPlacesOnPage,
  ].filter((warning) => warning !== false);

  return (
    <div className="note">
      <p>{words ? words.madeByComputer : text.staysInEnglish}</p>
      {/* A part that stays in English can be a warning, such as when to call 911. */}
      {words && kept > 0 && (
        <p>
          <strong>{words.partsInEnglish}</strong>
        </p>
      )}
      {warnings.length > 0 && (
        <ul className="warnings">
          {warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
      <details>
        <summary>{text.moreAboutPage}</summary>
        <p>{text.compareWithPage}</p>
        <p>{words?.onlyExplanationsInEnglish ?? text.onlyExplanations}</p>
        {hasPlaces && <p>{text.selectValue}</p>}
      </details>
    </div>
  );
}

type ValueProps = {
  source: string;
  value: Value;
  text: Strings;
  isSelected: boolean;
  hasPlace: boolean;
  onSelect: (value: Value, from: HTMLButtonElement) => void;
};

function ValueButton({
  source,
  value,
  text,
  isSelected,
  hasPlace,
  onSelect,
}: ValueProps) {
  const id = useId();
  const explanation = value.explanation
    ? value.explanation[text.language]
    : text.unclear;
  const isLost = isSelected && !hasPlace;
  // A screen reader says these after the name of the button.
  const descriptions = [
    explanation && `${id}-explanation`,
    isLost && `${id}-place`,
  ].filter(Boolean);
  return (
    <>
      <button
        type="button"
        className={`value ${value.explanation ? value.kind : "unclear"}`}
        aria-pressed={isSelected}
        aria-describedby={descriptions.join(" ") || undefined}
        onClick={(event) => onSelect(value, event.currentTarget)}
      >
        {source}
      </button>
      {explanation && (
        <span
          id={`${id}-explanation`}
          className="explanation"
          lang={text.language}
        >
          {` (${explanation})`}
        </span>
      )}
      {isLost && (
        <span
          id={`${id}-place`}
          className="no-place"
          lang={text.language}
          role="status"
        >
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
  unread: Box[];
  failed: boolean;
  onFail: () => void;
};

function PageImage(props: ImageProps) {
  const { document, index, text, boxes = [], unread, failed, onFail } = props;
  const [url, setUrl] = useState<string>();
  // Until the image has its size, a mark would scroll to the wrong place.
  const [loaded, setLoaded] = useState(false);

  const handleFailure = useEffectEvent(onFail);
  useEffect(() => {
    let current = true;
    let created: string | undefined;
    pageImage(document, index).then(
      (image) => {
        if (!current) return;
        created = URL.createObjectURL(image);
        setUrl(created);
      },
      () => current && handleFailure(),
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
      <img
        src={url}
        alt={text.originalPage}
        onLoad={() => setLoaded(true)}
        onError={onFail}
      />
      {loaded &&
        unread.map((box, number) => (
          <div key={number} className="unread" style={place(box)} />
        ))}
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
  return <div ref={element} className="mark" style={place(box)} />;
}

function place(box: Box) {
  const percent = (fraction: number) => `${fraction * 100}%`;
  return {
    left: percent(box.left),
    top: percent(box.top),
    width: percent(box.width),
    height: percent(box.height),
  };
}
