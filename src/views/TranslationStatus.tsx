import { useRef } from "react";
import { chooseModel } from "../backend";
import type { TranslationStrings } from "../strings";
import type { Translation } from "./useTranslation";

type Props = {
  translation: Translation;
  // How many segments the page has.
  count: number;
  words: TranslationStrings;
  onTryAgain: () => void;
};

// Says how far the translation of the page is, and asks for the model file when it is missing.
export function TranslationStatus(props: Props) {
  const { translation, count, words, onTryAgain } = props;
  const { status, results } = translation;
  const statusLine = useRef<HTMLParagraphElement>(null);
  const choosing = useRef(false);

  function tryAgain() {
    onTryAgain();
    // The button is about to disappear, and keyboard focus would be lost with it.
    statusLine.current?.focus();
  }

  async function choose() {
    if (choosing.current) return;
    choosing.current = true;
    if (await chooseModel()) tryAgain();
    choosing.current = false;
  }

  const ready = Object.keys(results).length;
  const progress = words.progress(ready, count);
  const isTranslating = status.stage === "translating";
  const failed = status.stage === "modelFailed";

  function message(): string {
    if (status.stage === "modelFailed") return words.problems[status.problem];
    if (!isTranslating || ready < count) return words[status.stage];
    const hasSpanish = Object.values(results).some((spanish) => spanish);
    return hasSpanish ? words.done : words.nothingTranslated;
  }

  return (
    <div className="translation">
      {/* Screen readers announce changes only if this element stays on the page. Progress is
          not part of it, because each segment would interrupt. */}
      <p role="status" tabIndex={-1} ref={statusLine}>
        {message()}
      </p>
      {(failed || status.stage === "noModel") && (
        <>
          <p>{words.whichModel}</p>
          <div className="answers">
            <button onClick={() => void choose()}>
              {failed ? words.chooseAnotherModel : words.chooseModel}
            </button>
            {failed && <button onClick={tryAgain}>{words.tryAgain}</button>}
          </div>
        </>
      )}
      {isTranslating && ready < count && (
        <>
          <progress value={ready} max={count} aria-label={progress} />
          <p>{progress}</p>
        </>
      )}
    </div>
  );
}
