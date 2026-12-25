// The only file that talks to the Rust backend. See src-tauri/src/document.rs.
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
  | "readerUnavailable";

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

export type Page = {
  lines: Part[][];
  hasHiddenText: boolean;
};

export type OpenDocument = {
  id: number;
  name: string;
  pages: Page[];
};

export type FileDrag =
  { stage: "over" } | { stage: "left" } | { stage: "dropped"; drop: number };

// These two calls reject with an OpenError.
export const chooseDocument = () =>
  invoke<OpenDocument | null>("choose_document");
export const openDropped = (drop: number) =>
  invoke<OpenDocument>("open_dropped", { drop });

export const closeDocument = () => invoke<void>("close_document");

export async function pageImage(document: number, page: number): Promise<Blob> {
  const png = await invoke<ArrayBuffer>("page_image", { document, page });
  return new Blob([png], { type: "image/png" });
}

// Returns a function that stops listening.
export function onFileDrag(handle: (drag: FileDrag) => void): () => void {
  const channel = new Channel<FileDrag>(handle);
  void invoke("watch_file_drags", { channel });
  return () => {
    channel.onmessage = () => {};
  };
}
