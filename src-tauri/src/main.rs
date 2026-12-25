// Keeps Windows release builds from opening a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod document;
mod page_view;

use document::Documents;
use extraction::PdfReader;
use tauri::{Manager, WindowEvent};

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let library = app.path().resource_dir()?.join(document::library_name());
            // Without PDFium the app still starts, and opening a PDF shows an error.
            app.manage(Documents::new(PdfReader::load(&library).ok()));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(event) = event {
                window.state::<Documents>().handle_drag(event);
            }
        })
        .invoke_handler(tauri::generate_handler![
            document::choose_document,
            document::watch_file_drags,
            document::open_dropped,
            document::page_image,
            document::close_document,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Tauri application");
}
