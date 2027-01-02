// Keeps Windows release builds from opening a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod closing;
mod column_tables;
#[cfg(test)]
mod development;
mod document;
#[cfg(feature = "translation")]
mod doses;
#[cfg(feature = "translation")]
mod model;
mod page_numbers;
mod page_view;
mod reader;
mod segments;
mod side_by_side;
mod time_tables;
#[cfg(feature = "translation")]
mod translation;
mod warning_headings;
mod wrapped_cells;

use std::time::Instant;

use closing::Closing;
use document::Documents;
use reader::Reader;
#[cfg(feature = "translation")]
use tauri::RunEvent;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::webview::PageLoadEvent;
use tauri::{Manager, WebviewWindow, Window, WindowEvent, Wry};
#[cfg(feature = "translation")]
use translation::Translator;

/// The languages that the reader can choose for the interface and the explanations.
const LANGUAGES: &[&str] = if cfg!(feature = "spanish") {
    &["en", "es"]
} else {
    &["en"]
};

fn main() {
    reader::serve_if_asked();
    // The release workflow checks this in the app that people download.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|first| first == "--languages")
    {
        println!("{}", LANGUAGES.join(" "));
        return;
    }
    #[cfg(feature = "translation")]
    model::serve_if_asked();

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(mac_menu).on_menu_event(|app, event| {
        if event.id() == QUIT
            && let Some(window) = app.get_webview_window("main")
        {
            // This fails only when the window is closing.
            let _ = window.close();
        }
    });
    // The page can crash on its own. Without this, the window would stay empty.
    #[cfg(target_os = "macos")]
    let builder = builder.on_web_content_process_terminate(|webview| {
        webview.state::<Documents>().forget_everything();
        #[cfg(feature = "translation")]
        translation::free_unused_model(webview.app_handle());
        // If this fails, the reader can still close the window.
        let _ = webview.reload();
    });
    builder
        .manage(Closing::default())
        .plugin(keep_page_while_open())
        .on_page_load(|webview, page| {
            // A new page shows no document, so Rust must not keep one. The first page can load
            // before `setup` adds `Documents`.
            if page.event() == PageLoadEvent::Started
                && let Some(documents) = webview.try_state::<Documents>()
            {
                documents.forget_everything();
                #[cfg(feature = "translation")]
                translation::free_unused_model(webview.app_handle());
            }
        })
        .setup(|app| {
            let program = std::env::current_exe()?;
            #[cfg(feature = "translation")]
            app.manage(Translator::new(
                program.clone(),
                app.path().app_config_dir().ok(),
            ));
            #[cfg(target_os = "macos")]
            let library = reader::own_library()?;
            #[cfg(windows)]
            let library = app.path().resource_dir()?.join(document::library_name());
            // Without PDFium the app still starts, and opening a PDF shows an error.
            app.manage(Documents::new(Reader::new(program, library)));
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::DragDrop(event) => window.state::<Documents>().handle_drag(event),
            WindowEvent::CloseRequested { api, .. } => {
                let is_asking = ask_before_closing(window);
                if is_asking {
                    api.prevent_close();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            document::choose_document,
            document::watch_file_drags,
            document::open_dropped,
            document::show_document,
            document::stop_opening,
            document::page_image,
            document::close_document,
            #[cfg(feature = "translation")]
            translation::choose_model,
            #[cfg(feature = "translation")]
            translation::translate_page,
            #[cfg(feature = "translation")]
            translation::stop_translation,
            closing::watch_window_close,
            closing::close_question_shown,
            closing::close_window,
            set_zoom,
            languages,
            licenses,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the Tauri application")
        .run(|_app, _event| {
            #[cfg(feature = "translation")]
            if let RunEvent::Exit = _event {
                _app.state::<Translator>().close();
            }
        });
}

/// Makes everything in the window larger or smaller. The interface chooses the sizes.
#[tauri::command]
fn set_zoom(window: WebviewWindow, zoom: f64) -> tauri::Result<()> {
    window.set_zoom(zoom)
}

#[tauri::command]
fn languages() -> &'static [&'static str] {
    LANGUAGES
}

/// The licenses of everything in the app. The program contains the text, so it cannot be missing.
#[tauri::command]
fn licenses() -> &'static str {
    include_str!("../licenses.txt")
}

/// Stops a reload, such as F5 on Windows, while a document is open. It would empty the window
/// without a question. Tauri offers this check only to plugins.
fn keep_page_while_open() -> TauriPlugin<Wry> {
    PluginBuilder::new("keep-page-while-open")
        .on_navigation(|webview, _| {
            let documents = webview.try_state::<Documents>();
            !documents.is_some_and(|documents| documents.is_open())
        })
        .build()
}

/// Asks the reader about the open document. Returns false if there is nothing to ask, or if the
/// interface does not answer, and then the window can close.
fn ask_before_closing(window: &Window) -> bool {
    if !window.state::<Documents>().is_open() || !window.state::<Closing>().ask(Instant::now()) {
        return false;
    }
    // The reader can close a minimized window, and must still see the question. If one of these
    // calls fails, the question waits in the window.
    let _ = window.unminimize();
    let _ = window.set_focus();
    true
}

#[cfg(target_os = "macos")]
const QUIT: &str = "quit";

/// The default menu with another "Quit". The default one ends the app at once, without
/// `CloseRequested`. This one closes the window, which also ends the app.
#[cfg(target_os = "macos")]
fn mac_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<Wry>> {
    use tauri::menu::{Menu, MenuItem};

    let menu = Menu::default(app)?;
    let menus = menu.items()?;
    // "Quit" is the last item of the first menu, which has the name of the app.
    if let Some(app_menu) = menus.first().and_then(|first| first.as_submenu()) {
        app_menu.remove_at(app_menu.items()?.len() - 1)?;
        let title = format!("Quit {}", app.package_info().name);
        let quit = MenuItem::with_id(app, QUIT, title, true, Some("Cmd+Q"))?;
        app_menu.append(&quit)?;
    }
    Ok(menu)
}
