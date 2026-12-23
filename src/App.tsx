import { useEffect, useState } from "react";
import { languageFromLocale, strings, type Language } from "./strings";

// Each language keeps its own name, so that readers can find it from either interface.
const languageNames: [Language, string][] = [
  ["en", "English"],
  ["es", "Español"],
];

export function App() {
  const [language, setLanguage] = useState(() =>
    languageFromLocale(navigator.language),
  );
  const text = strings[language];

  // Screen readers use this attribute to choose a voice.
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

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
                onChange={() => setLanguage(code)}
              />
              {name}
            </label>
          ))}
        </fieldset>
      </header>
      <main />
      <footer>{text.disclaimer}</footer>
    </>
  );
}
