import { useEffect, useState } from "react";
import {
  translatePage,
  type ModelProblem,
  type OpenDocument,
  type SpanishPart,
} from "../backend";

type Status =
  | { stage: "preparing" | "noModel" | "loadingModel" | "translating" }
  | { stage: "modelFailed"; problem: ModelProblem };

export type Translation = {
  status: Status;
  // The Spanish of each finished segment, or null for a segment that stays in English.
  results: Record<number, SpanishPart[] | null>;
};

const start: Translation = { status: { stage: "preparing" }, results: {} };

// Translates one page while `isOn` is true. Use it in a component with a new key for each page, so
// that an old translation never stays beside new text.
export function useTranslation(
  document: OpenDocument,
  index: number,
  isOn: boolean,
): [Translation, tryAgain: () => void] {
  const [translation, setTranslation] = useState(start);
  const [attempt, setAttempt] = useState(0);

  // Turning it on again starts from the beginning.
  const [wasOn, setWasOn] = useState(isOn);
  if (isOn !== wasOn) {
    setWasOn(isOn);
    setTranslation(start);
  }

  useEffect(() => {
    if (!isOn) return;
    return translatePage(document.id, index, (progress) =>
      setTranslation(({ status, results }) => {
        switch (progress.stage) {
          case "translated":
            results = { ...results, [progress.segment]: progress.spanish };
            return { status, results };
          case "keptOriginal":
            results = { ...results, [progress.segment]: null };
            return { status, results };
          default:
            return { status: progress, results };
        }
      }),
    );
  }, [document.id, index, isOn, attempt]);

  function tryAgain() {
    setTranslation(start);
    setAttempt((last) => last + 1);
  }

  return [translation, tryAgain];
}
