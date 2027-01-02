import type { ModelProblem, OpenError } from "./backend";

export type Language = "en" | "es";

export type Strings = {
  language: Language;
  languageLabel: string;
  largerText: string;
  smallerText: string;
  licenses: string;
  disclaimer: string;
  openPrompt: string;
  openFile: string;
  openAnother: string;
  close: string;
  closeQuestion: string;
  nothingIsSaved: string;
  keepOpen: string;
  confirmClose: string;
  /** Comes before the reason, which is one of `errors`. */
  stillOpen: string;
  opening: string;
  stopOpening: string;
  previousPage: string;
  nextPage: string;
  pageNumber: (page: number, count: number) => string;
  originalPage: string;
  pageImageFailed: string;
  extractedText: string;
  staysInEnglish: string;
  selectValue: string;
  /** Stands beside a value that the app cannot explain. */
  unclear: string;
  unclearNote: string;
  noPlace: string;
  noPlacesOnPage: string;
  moreAboutPage: string;
  onlyExplanations: string;
  checkBoxes: string;
  compareWithPage: string;
  noText: string;
  hiddenText: string;
  unknownCharacter: string;
  unreadAreas: string;
  /** The app read the text, but its order, its columns or its heading may be lost. */
  unorderedAreas: string;
  /** Comes after `unreadAreas` and `unorderedAreas` when the page image is there. */
  unreadAreasMarked: string;
  /** Pages are numbers such as "1, 3–5". */
  pagesWithUnreadAreas: (pages: string) => string;
  pagesWithUnorderedAreas: (pages: string) => string;
  unreadPages: (pages: string) => string;
  unreadPage: string;
  /** Stands below a line with words that an unread area covers. */
  unreadLine: string;
  /** Stands below a line with words that may not belong together. */
  mixedLine: string;
  errors: Record<OpenError, string>;
  /** Null in English, because the app does not translate into English. */
  translation: TranslationStrings | null;
};

export type TranslationStrings = {
  noModel: string;
  whichModel: string;
  chooseModel: string;
  chooseAnotherModel: string;
  tryAgain: string;
  preparing: string;
  loadingModel: string;
  translating: string;
  done: string;
  nothingTranslated: string;
  progress: (ready: number, count: number) => string;
  /** Takes the place of `staysInEnglish` when the page has translations. */
  madeByComputer: string;
  partsInEnglish: string;
  /** Takes the place of `onlyExplanations` when the page has translations. */
  onlyExplanationsInEnglish: string;
  /** Stands at the end of a part that has no translation. */
  notTranslated: string;
  problems: Record<ModelProblem, string>;
};

// Jorge must review every change to the Spanish text. See AGENTS.md.
export const strings: Record<Language, Strings> = {
  en: {
    language: "en",
    languageLabel: "Language",
    largerText: "Larger text",
    smallerText: "Smaller text",
    licenses: "Licenses",
    disclaimer:
      "This is not medical advice. Always follow your doctor's instructions and contact your healthcare provider with questions.",
    openPrompt: "Drop a PDF here, or choose one from your computer.",
    openFile: "Choose a PDF",
    openAnother: "Open another PDF",
    close: "Close document",
    closeQuestion: "Close this document?",
    nothingIsSaved:
      "The app does not save anything: if you close this document, you will lose this session and need to open the PDF again.",
    keepOpen: "No, keep it open",
    confirmClose: "Yes, close it",
    stillOpen: "This document is still open. The other file did not open:",
    opening: "Opening…",
    stopOpening: "Stop opening the PDF",
    previousPage: "Previous page",
    nextPage: "Next page",
    pageNumber: (page, count) => `Page ${page} of ${count}`,
    originalPage: "Original page",
    pageImageFailed: "The app could not show this page.",
    extractedText: "Text the app read",
    staysInEnglish:
      "The app does not reword the sentences, and some text may be missing: compare them with the original page.",
    selectValue:
      "Select a marked value to see where it is on the original page. The app may not mark every value.",
    unclear: "not clear",
    unclearNote:
      "“Not clear”: the app cannot explain that part. Check the original page or ask your care team.",
    noPlace:
      "The app cannot show where this is. Look for it on the original page.",
    noPlacesOnPage:
      "The app cannot show where the values are on this page. Look for them on the original page.",
    moreAboutPage: "More about this page",
    onlyExplanations:
      "The app only adds short explanations in parentheses. The rest is exactly as the app read it in the document.",
    checkBoxes:
      "This page has check boxes: some items may not apply to you. See which ones are marked on the original page.",
    compareWithPage:
      "Some text may be missing or out of order. Compare it with the original page.",
    noText:
      "The app found no text it can read on this page. The page may be a scan or a photo, and the app cannot read those yet.",
    hiddenText:
      "This PDF has hidden text on this page. It is not included here, because it may not match what you see.",
    unknownCharacter:
      "The symbol � marks a place where the app could not read the text or left out hidden text. Check the original page.",
    unreadAreas:
      "The app could not read some parts of this page, such as pictures. Check them on the original page.",
    unorderedAreas:
      "The app read some parts of this page, but may show the text in the wrong order, in the wrong column, or without its heading. For example, a list may be missing its heading “Do not take”. The heading may be on an earlier page. Check these parts on the original page.",
    unreadAreasMarked: "They have a dashed outline on the page image.",
    pagesWithUnreadAreas: (pages) =>
      `Pages with something that the app could not read: ${pages}. Check each place on the original page: it may be only a logo, or it may be an instruction.`,
    pagesWithUnorderedAreas: (pages) =>
      `Pages where the app may show text in the wrong order, in the wrong column, or without its heading, such as “Do not take”: ${pages}. Check each place on the original page before you use this text.`,
    unreadPages: (pages) =>
      `Pages that the app could not read or check: ${pages}. Read the original, or ask your care team.`,
    unreadPage:
      "The app could not check this page. The text here may be wrong or incomplete. Read the original page, or ask your care team.",
    unreadLine:
      "The page shows something here that the app could not read. Read this line on the original page, or ask your care team.",
    mixedLine:
      "Some words on this line may not belong together. Check the original page.",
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
      notProtected:
        "The app did not open this PDF, because the protection that keeps harmful files away from your computer did not start.",
      tooSlow:
        "The app stopped reading this PDF because it took too long. The file may be too complex.",
    },
    translation: null,
  },
  es: {
    language: "es",
    languageLabel: "Idioma",
    largerText: "Texto más grande",
    smallerText: "Texto más pequeño",
    licenses: "Licencias",
    disclaimer:
      "Esto no es un consejo médico. Siga siempre las instrucciones de su médico y comuníquese con su proveedor de atención médica si tiene preguntas.",
    openPrompt: "Arrastre un PDF aquí o elija uno de su computadora.",
    openFile: "Elegir un PDF",
    openAnother: "Abrir otro PDF",
    close: "Cerrar documento",
    closeQuestion: "¿Quiere cerrar este documento?",
    nothingIsSaved:
      "La aplicación no guarda nada: si cierra este documento, perderá esta sesión y tendrá que abrir el PDF de nuevo.",
    keepOpen: "No, dejarlo abierto",
    confirmClose: "Sí, cerrarlo",
    stillOpen: "Este documento sigue abierto. El otro archivo no se abrió:",
    opening: "Abriendo…",
    stopOpening: "Cancelar la apertura del PDF",
    previousPage: "Página anterior",
    nextPage: "Página siguiente",
    pageNumber: (page, count) => `Página ${page} de ${count}`,
    originalPage: "Página original",
    pageImageFailed: "La aplicación no pudo mostrar esta página.",
    extractedText: "Texto que leyó la aplicación",
    staysInEnglish:
      "Las oraciones siguen en inglés y es posible que falte texto: compárelas con la página original.",
    selectValue:
      "Elija un valor marcado para ver dónde está en la página original. Es posible que la aplicación no marque todos los valores.",
    unclear: "no está claro",
    unclearNote:
      "“No está claro”: la aplicación no puede explicar esa parte. Revise la página original o pregunte a su equipo de atención médica.",
    noPlace:
      "La aplicación no puede mostrar dónde está esto. Búsquelo en la página original.",
    noPlacesOnPage:
      "La aplicación no puede mostrar dónde están los valores en esta página. Búsquelos en la página original.",
    moreAboutPage: "Más sobre esta página",
    onlyExplanations:
      "La aplicación solo agrega explicaciones cortas entre paréntesis. El resto está tal como la aplicación lo leyó en el documento.",
    checkBoxes:
      "Esta página tiene casillas: es posible que algunas indicaciones no sean para usted. Vea cuáles están marcadas en la página original.",
    compareWithPage:
      "Es posible que falte texto o que esté en otro orden. Compárelo con la página original.",
    noText:
      "La aplicación no encontró texto que pueda leer en esta página. Puede ser una página escaneada o una foto, y la aplicación todavía no puede leerlas.",
    hiddenText:
      "Este PDF tiene texto oculto en esta página. No se incluye aquí porque puede no coincidir con lo que usted ve.",
    unknownCharacter:
      "El símbolo � marca un lugar donde la aplicación no pudo leer el texto o dejó fuera texto oculto. Revise la página original.",
    unreadAreas:
      "La aplicación no pudo leer algunas partes de esta página, como imágenes. Revíselas en la página original.",
    unorderedAreas:
      "La aplicación leyó algunas partes de esta página, pero es posible que muestre el texto en el orden equivocado, en la columna equivocada o sin su título. Por ejemplo, a una lista puede faltarle el título “Do not take” (no tome). El título puede estar en una página anterior. Revise estas partes en la página original.",
    unreadAreasMarked: "Tienen un borde de rayas en la imagen de la página.",
    pagesWithUnreadAreas: (pages) =>
      `Páginas con algo que la aplicación no pudo leer: ${pages}. Revise cada lugar en la página original: puede ser solo un logotipo o puede ser una indicación.`,
    pagesWithUnorderedAreas: (pages) =>
      `Páginas donde la aplicación puede mostrar texto en el orden equivocado, en la columna equivocada o sin su título, como “Do not take” (no tome): ${pages}. Revise cada lugar en la página original antes de usar este texto.`,
    unreadPages: (pages) =>
      `Páginas que la aplicación no pudo leer o revisar: ${pages}. Lea el original o pregunte a su equipo de atención médica.`,
    unreadPage:
      "La aplicación no pudo revisar esta página. Es posible que este texto tenga errores o esté incompleto. Lea la página original o pregunte a su equipo de atención médica.",
    unreadLine:
      "Aquí la página muestra algo que la aplicación no pudo leer. Lea esta línea en la página original o pregunte a su equipo de atención médica.",
    mixedLine:
      "Es posible que algunas palabras de esta línea no vayan juntas. Revise la página original.",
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
      notProtected:
        "La aplicación no abrió este PDF porque no se activó la protección que evita que un archivo dañino afecte su computadora.",
      tooSlow:
        "La aplicación dejó de leer este PDF porque tardaba demasiado. Es posible que el archivo sea demasiado complejo.",
    },
    translation: {
      noModel:
        "La aplicación puede traducir partes de esta página con un modelo de lenguaje, un archivo que usted descarga una sola vez. Su documento no sale de su computadora.",
      whichModel:
        "Elija el archivo gemma-4-E4B_q4_0-it.gguf (5.2 GB). La aplicación no acepta ningún otro archivo.",
      chooseModel: "Elegir el archivo del modelo",
      chooseAnotherModel: "Elegir otro archivo",
      tryAgain: "Intentar de nuevo",
      preparing: "Preparando la traducción…",
      loadingModel:
        "Revisando y cargando el modelo de lenguaje. Esto puede tardar un minuto.",
      translating: "Traduciendo esta página…",
      done: "La aplicación terminó esta página.",
      nothingTranslated:
        "La aplicación terminó esta página. No pudo traducir ninguna parte de forma segura.",
      progress: (ready, count) => `${ready} de ${count} partes listas`,
      madeByComputer:
        "Una computadora hizo la traducción al español y puede tener errores. También es posible que falte texto. Compárela con el inglés y con la página original. Si algo no está claro, pregunte a su médico o farmacéutico.",
      partsInEnglish:
        "Las partes que dicen “sin traducir” siguen en inglés, porque la aplicación no pudo traducirlas de forma segura. Pueden tener advertencias importantes. Si no las entiende, pregunte a su equipo de atención médica.",
      onlyExplanationsInEnglish:
        "En el texto en inglés, la aplicación solo agrega explicaciones cortas entre paréntesis. El resto está tal como la aplicación lo leyó en el documento.",
      notTranslated: "sin traducir",
      problems: {
        cannotReadFile:
          "La aplicación no pudo leer el archivo del modelo. Es posible que lo hayan movido o borrado.",
        wrongFile:
          "Este no es el archivo del modelo que necesita la aplicación, o la descarga no está completa.",
        cannotLoad:
          "La aplicación no pudo cargar el modelo de lenguaje. Es posible que la computadora no tenga suficiente memoria libre. Cierre otros programas e intente de nuevo.",
      },
    },
  },
};

// `locale` is a tag such as "es-MX". Every language except Spanish falls back to English.
export function languageFromLocale(locale: string): Language {
  return locale.toLowerCase().split("-")[0] === "es" ? "es" : "en";
}
