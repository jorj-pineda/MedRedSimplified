import { useEffect, useId, useRef } from "react";
import type { Strings } from "../strings";

type Props = {
  isOpen: boolean;
  text: Strings;
  onAnswer: (discard: boolean) => void;
};

// It stays in the page while it is closed, because `close()` puts the focus back where it was.
export function CloseDialog({ isOpen, text, onAnswer }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  // How many `close` events come from the code below, and not from Escape. The browser sends them
  // later, when there can be a new question that they must not answer.
  const ownCloses = useRef(0);
  const title = useId();
  const reason = useId();

  useEffect(() => {
    if (!isOpen) return;
    const element = dialog.current;
    element?.showModal();
    keep.current?.focus();
    return () => {
      if (!element?.open) return;
      ownCloses.current += 1;
      element.close();
    };
  }, [isOpen]);

  return (
    // Escape closes the dialog by itself, which means "keep".
    <dialog
      ref={dialog}
      aria-labelledby={title}
      aria-describedby={reason}
      onClose={() => {
        if (ownCloses.current > 0) ownCloses.current -= 1;
        else onAnswer(false);
      }}
    >
      <h2 id={title}>{text.closeQuestion}</h2>
      <p id={reason}>{text.nothingIsSaved}</p>
      <div className="answers">
        <button ref={keep} onClick={() => onAnswer(false)}>
          {text.keepOpen}
        </button>
        <button onClick={() => onAnswer(true)}>{text.confirmClose}</button>
      </div>
    </dialog>
  );
}
