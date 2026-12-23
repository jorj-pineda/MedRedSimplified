// The only file that talks to the Rust backend. See src-tauri/src/document.rs.
import { Channel, invoke } from "@tauri-apps/api/core";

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
