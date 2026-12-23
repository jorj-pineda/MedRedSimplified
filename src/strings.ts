export type Language = "en" | "es";

type Strings = {
  languageLabel: string;
  disclaimer: string;
};

// Jorge must review every change to the Spanish text. See AGENTS.md.
export const strings: Record<Language, Strings> = {
  en: {
    languageLabel: "Language",
    disclaimer:
      "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.",
  },
  es: {
    languageLabel: "Idioma",
    disclaimer:
      "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.",
  },
};

// `locale` is a tag such as "es-MX". Every language except Spanish falls back to English.
export function languageFromLocale(locale: string): Language {
  return locale.toLowerCase().split("-")[0] === "es" ? "es" : "en";
}
