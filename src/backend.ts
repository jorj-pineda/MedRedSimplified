// The only file that talks to the Rust backend. See document.rs, translation.rs,
// closing.rs and main.rs in src-tauri/src.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Language } from "./strings";

export type OpenError =
  | "moreThanOneFile"
  | "cannotReadFile"
  | "fileTooLarge"
  | "tooManyPages"
  | "notAPdf"
  | "passwordProtected"
  | "unreadable"
  | "readerUnavailable"
  | "notProtected"
  | "tooSlow";

// Fractions of the page image, from its top-left corner.
export type Box = { left: number; top: number; width: number; height: number };

export type Value = {
  kind: "amount" | "date" | "term" | "medicine";
  // Empty text means that the value needs no explanation in that language.
  // Null means that the app cannot explain the value, and the reader must know.
  explanation: Record<Language, string> | null;
  // Empty when the app is not certain where the value is.
  boxes: Box[];
};

// A value, or the plain text between two values.
export type Part = { text: string; value: Value | null };

// Lines of a page that the app translates together: from `start` to the line before `end`.
export type Segment = { start: number; end: number };

export type Page = {
  lines: Part[][];
  // They follow each other and cover every line.
  segments: Segment[];
  hasHiddenText: boolean;
  // Places that the reader must check on the page, such as a picture.
  unread: Box[];
  // How many of the last ones are around text that the app did read, but whose order, columns or
  // heading may be lost.
  unordered: number;
  // The app could not read or check any of this page. Then `unreadLines` is empty.
  isUnread: boolean;
  // Lines with words that an unread area covers, counted from zero.
  unreadLines: number[];
  // Lines with words that may not belong together, counted from zero.
  mixedLines: number[];
};

export type OpenDocument = {
  id: number;
  name: string;
  pages: Page[];
  // False when the app has no translation. Then no other translation call works.
  canTranslate: boolean;
};

export type FileDrag =
  { stage: "over" } | { stage: "left" } | { stage: "dropped"; drop: number };

export type ModelProblem = "cannotReadFile" | "wrongFile" | "cannotLoad";

export type SpanishPart = {
  text: string;
  // The text is a value in English, copied from the document.
  isSource: boolean;
  explanation: string | null;
};

export type TranslationProgress =
  | { stage: "noModel" }
  | { stage: "loadingModel" }
  | { stage: "modelFailed"; problem: ModelProblem }
  | { stage: "translating" }
  | { stage: "translated"; segment: number; spanish: SpanishPart[] }
  | { stage: "keptOriginal"; segment: number };

// These two calls reject with an OpenError, and return null if the reader cancels.
export const chooseDocument = () =>
  invoke<OpenDocument | null>("choose_document");
export const openDropped = (drop: number) =>
  invoke<OpenDocument | null>("open_dropped", { drop });
// Call this right before showing a document that opened. It replaces the one that was open before.
export const showDocument = (document: number) =>
  invoke<void>("show_document", { document });
export const stopOpening = () => invoke<void>("stop_opening");

export const closeDocument = () => invoke<void>("close_document");

export async function pageImage(document: number, page: number): Promise<Blob> {
  const png = await invoke<ArrayBuffer>("page_image", { document, page });
  return new Blob([png], { type: "image/png" });
}

// Returns false if the reader cancels the file picker.
export const chooseModel = () => invoke<boolean>("choose_model");

// Returns a function that stops the translation. Nothing arrives after that.
export function translatePage(
  document: number,
  page: number,
  handle: (progress: TranslationProgress) => void,
): () => void {
  const channel = new Channel<TranslationProgress>(handle);
  void invoke("translate_page", { document, page, channel });
  return () => {
    channel.onmessage = () => {};
    void invoke("stop_translation", { request: channel.id });
  };
}

// The size of everything in the window. 1 is the normal size.
export const setZoom = (zoom: number) => invoke<void>("set_zoom", { zoom });

// Public builds offer only English. The explanations have no Spanish then.
export const languages = () => invoke<Language[]>("languages");

export const licenses = () => invoke<string>("licenses");

// Closes the window without a question, also when a document is open.
export const closeWindow = () => invoke<void>("close_window");

// Calls `ask` when the reader tries to close the window while a document is open. The backend keeps
// the window open, and expects an answer: without one, the next try closes the window.
// Returns a function that stops listening.
export function onWindowClose(ask: () => void): () => void {
  const channel = new Channel<null>(() => {
    ask();
    void invoke("close_question_shown");
  });
  void invoke("watch_window_close", { channel });
  return () => {
    channel.onmessage = () => {};
  };
}

// Returns a function that stops listening.
export function onFileDrag(handle: (drag: FileDrag) => void): () => void {
  const channel = new Channel<FileDrag>(handle);
  void invoke("watch_file_drags", { channel });
  return () => {
    channel.onmessage = () => {};
  };
}
