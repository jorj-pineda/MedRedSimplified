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

function startingLanguage(): Language {
  const saved = localStorage.getItem(storageKey);
  if (saved === "en" || saved === "es") return saved;
  return languageFromLocale(navigator.language);
}

export function App() {
  const [language, setLanguage] = useState(startingLanguage);
  const text = strings[language];
  useZoom();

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
      </header>
      <DocumentView text={text} />
      <Disclaimer text={text.disclaimer} />
    </>
  );
}
