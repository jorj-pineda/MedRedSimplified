import type { OpenError } from "./backend";

export type Language = "en" | "es";

export type Strings = {
  languageLabel: string;
  disclaimer: string;
  openPrompt: string;
  openFile: string;
  openAnother: string;
  close: string;
  opening: string;
  previousPage: string;
  nextPage: string;
  pageNumber: (page: number, count: number) => string;
  originalPage: string;
  pageImageFailed: string;
  extractedText: string;
  /** Documents are in English, so only the other languages need this note. */
  notTranslated?: string;
  compareWithPage: string;
  noText: string;
  hiddenText: string;
  unknownCharacter: string;
  errors: Record<OpenError, string>;
};

// Jorge must review every change to the Spanish text. See AGENTS.md.
export const strings: Record<Language, Strings> = {
  en: {
    languageLabel: "Language",
    disclaimer:
      "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.",
    openPrompt: "Drop a PDF here, or choose one from your computer.",
    openFile: "Choose a PDF",
    openAnother: "Open another PDF",
    close: "Close document",
    opening: "Opening…",
    previousPage: "Previous page",
    nextPage: "Next page",
    pageNumber: (page, count) => `Page ${page} of ${count}`,
    originalPage: "Original page",
    pageImageFailed: "The app could not show this page.",
    extractedText: "Text the app read",
    compareWithPage:
      "Some text may be missing or out of order. Compare it with the original page.",
    noText:
      "The app found no text it can read on this page. The page may be a scan or a photo, and the app cannot read those yet.",
    hiddenText:
      "This PDF has hidden text on this page. It is not included here, because it may not match what you see.",
    unknownCharacter:
      "The symbol � marks a place where the app could not read the text or left out hidden text. Check the original page.",
    errors: {
      moreThanOneFile: "Open one file at a time.",
      cannotReadFile: "The app could not open this file.",
      fileTooLarge: "This file is too large. The limit is 100 MB.",
      tooManyPages: "This PDF has too many pages. The limit is 200 pages.",
      notAPdf: "This file is not a PDF, or it is damaged.",
      passwordProtected:
        "This PDF is locked with a password. The app cannot open locked files.",
      unreadable:
        "The app could not read all of this PDF. The file may be damaged.",
      readerUnavailable:
        "A part of the app that reads PDFs is missing. Install the app again.",
    },
  },
  es: {
    languageLabel: "Idioma",
    disclaimer:
      "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.",
    openPrompt: "Arrastre un PDF aquí o elija uno de su computadora.",
    openFile: "Elegir un PDF",
    openAnother: "Abrir otro PDF",
    close: "Cerrar documento",
    opening: "Abriendo…",
    previousPage: "Página anterior",
    nextPage: "Página siguiente",
    pageNumber: (page, count) => `Página ${page} de ${count}`,
    originalPage: "Página original",
    pageImageFailed: "La aplicación no pudo mostrar esta página.",
    extractedText: "Texto que leyó la aplicación",
    notTranslated:
      "Este texto está en inglés, igual que el documento original. La aplicación todavía no puede traducirlo.",
    compareWithPage:
      "Es posible que falte texto o que esté en otro orden. Compárelo con la página original.",
    noText:
      "La aplicación no encontró texto que pueda leer en esta página. Puede ser una página escaneada o una foto, y la aplicación todavía no puede leerlas.",
    hiddenText:
      "Este PDF tiene texto oculto en esta página. No se incluye aquí porque puede no coincidir con lo que usted ve.",
    unknownCharacter:
      "El símbolo � marca un lugar donde la aplicación no pudo leer el texto o dejó fuera texto oculto. Revise la página original.",
    errors: {
      moreThanOneFile: "Abra un solo archivo a la vez.",
      cannotReadFile: "La aplicación no pudo abrir este archivo.",
      fileTooLarge: "Este archivo es demasiado grande. El límite es de 100 MB.",
      tooManyPages:
        "Este PDF tiene demasiadas páginas. El límite es de 200 páginas.",
      notAPdf: "Este archivo no es un PDF o está dañado.",
      passwordProtected:
        "Este PDF está protegido con una contraseña. La aplicación no puede abrir archivos protegidos.",
      unreadable:
        "La aplicación no pudo leer todo este PDF. Es posible que el archivo esté dañado.",
      readerUnavailable:
        "Falta una parte de la aplicación que lee los PDF. Instale la aplicación de nuevo.",
    },
  },
};

// `locale` is a tag such as "es-MX". Every language except Spanish falls back to English.
export function languageFromLocale(locale: string): Language {
  return locale.toLowerCase().split("-")[0] === "es" ? "es" : "en";
}
