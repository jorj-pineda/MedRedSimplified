// Keeps Windows release builds from opening a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod document;

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};

use document::Documents;
use extraction::PdfReader;
use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let library = format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}");
            let library = app.path().resource_dir()?.join(library);
            // Without PDFium the app still starts, and opening a PDF shows an error.
            app.manage(Documents::new(PdfReader::load(&library).ok()));
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::DragDrop(event) = event else {
                return;
            };
            let stage = match event {
                DragDropEvent::Enter { .. } => "over",
                DragDropEvent::Drop { paths, .. } => {
                    window.state::<Documents>().remember_dropped(paths.clone());
                    "dropped"
                }
                DragDropEvent::Leave => "left",
                _ => return,
            };
            // The interface learns that a file was dropped, but not where the file is.
            let _ = window.emit("file-drag", stage);
        })
        .invoke_handler(tauri::generate_handler![
            document::choose_document,
            document::open_dropped,
            document::page_image,
            document::close_document,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Tauri application");
}
