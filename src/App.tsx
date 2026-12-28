import { useEffect, useState } from "react";
import { languageFromLocale, strings, type Language } from "./strings";
import { useZoom } from "./useZoom";
import { Disclaimer } from "./views/Disclaimer";
import { DocumentView } from "./views/DocumentView";

const storageKey = "language";

// Each language keeps its own name, so that readers can find it from either interface.
const languageNames: [Language, string][] = [
  ["en", "English"],
  ["es", "Español"],
];

function startingLanguage(offered: Language[]): Language {
  const saved = localStorage.getItem(storageKey);
  const wanted = [saved, languageFromLocale(navigator.language)];
  for (const choice of wanted) {
    const language = offered.find((language) => language === choice);
    if (language) return language;
  }
  return "en";
}

// The new size moves everything, and the button must stay in view for the next press. The disclaimer
// tells the browser its new height at the end of the next frame, so this waits for the one after it.
function press(button: HTMLButtonElement, change?: () => void) {
  // Safari does not focus a button that the reader clicks.
  button.focus();
  if (!change) return;
  const keepInView = () => button.scrollIntoView({ block: "nearest" });
  const afterLayout = () =>
    requestAnimationFrame(() => requestAnimationFrame(keepInView));
  window.addEventListener("resize", afterLayout, { once: true });
  change();
}

export function App({ languages }: { languages: Language[] }) {
  const [language, setLanguage] = useState(() => startingLanguage(languages));
  const text = strings[language];
  const { larger, smaller } = useZoom();

  // Screen readers use this attribute to choose a voice.
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  function chooseLanguage(choice: Language) {
    localStorage.setItem(storageKey, choice);
    setLanguage(choice);
  }

  return (
    <>
      <header>
        <h1>MedRed Simplified</h1>
        {languages.length > 1 && (
          <fieldset>
            <legend>{text.languageLabel}</legend>
            {languageNames.map(([code, name]) => (
              <label key={code} lang={code}>
                <input
                  type="radio"
                  name="language"
                  checked={language === code}
                  onChange={() => chooseLanguage(code)}
                />
                {name}
              </label>
            ))}
          </fieldset>
        )}
        {/* Like the other buttons, never `disabled`, because that would lose the focus. */}
        <div className="text-size">
          <button
            aria-disabled={!smaller}
            onClick={(event) => press(event.currentTarget, smaller)}
          >
            {text.smallerText}
          </button>
          <button
            aria-disabled={!larger}
            onClick={(event) => press(event.currentTarget, larger)}
          >
            {text.largerText}
          </button>
        </div>
      </header>
      <DocumentView text={text} />
      <Disclaimer text={text.disclaimer} />
    </>
  );
}
