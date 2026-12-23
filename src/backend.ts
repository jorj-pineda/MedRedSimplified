// The only file that talks to the Rust backend. See src-tauri/src/document.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type OpenError =
  | "moreThanOneFile"
  | "cannotReadFile"
  | "fileTooLarge"
  | "tooManyPages"
  | "notAPdf"
  | "passwordProtected"
  | "unreadable"
  | "readerUnavailable";

export type Page = {
  lines: string[];
  hasHiddenText: boolean;
};

export type OpenDocument = {
  id: number;
  name: string;
  pages: Page[];
};

export type FileDrag = "over" | "left" | "dropped";

// These two calls reject with an OpenError.
export const chooseDocument = () =>
  invoke<OpenDocument | null>("choose_document");
export const openDropped = () => invoke<OpenDocument>("open_dropped");

export const closeDocument = () => invoke<void>("close_document");

export async function pageImage(document: number, page: number): Promise<Blob> {
  const png = await invoke<ArrayBuffer>("page_image", { document, page });
  return new Blob([png], { type: "image/png" });
}

// Returns a function that stops listening.
export function onFileDrag(handle: (stage: FileDrag) => void): () => void {
  const stop = listen<FileDrag>("file-drag", (event) => handle(event.payload));
  return () => void stop.then((unlisten) => unlisten());
}
