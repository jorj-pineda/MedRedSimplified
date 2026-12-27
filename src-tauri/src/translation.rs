//! Translates one page at a time into Spanish, and sends each part to the interface when it is
//! ready.
//!
//! The model loads at the first translation, in a process of its own, and stays in memory until the
//! document closes.
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

#[cfg(test)]
mod context_tests;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use rewriting::{DateOrder, ModelError, Part, Reason, Translation, VerifiedRewrite};
use serde::{Serialize, Serializer};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::document::Documents;
use crate::doses;
use crate::model::ModelProcess;
use crate::page_view::PageView;
use crate::segments::{Place, Segment};

/// The interface has a message for each of these in `src/strings.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelProblem {
    CannotReadFile,
    WrongFile,
    CannotLoad,
}

/// The text of a document, in the parts that the app translates one at a time. It comes from the
/// same lines that the interface shows.
pub struct EnglishText {
    pages: Vec<Vec<Source>>,
    dates: Option<DateOrder>,
}

struct Source {
    text: String,
    /// If this is false, the text must stay in the original.
    can_translate: bool,
    /// The line above that can change the meaning of this text.
    introduction: Option<Place>,
}

impl EnglishText {
    pub fn new(pages: &[PageView]) -> Self {
        let mut lines_of_document = Vec::new();
        let mut sources = Vec::new();
        for page in pages {
            let lines: Vec<String> = page
                .lines
                .iter()
                .map(|line| line.iter().map(|part| part.text.as_str()).collect())
                .collect();
            let source = |segment: &Segment| {
                let text = lines[segment.start..segment.end].join(" ");
                Source {
                    can_translate: segment.can_translate && !doses::lacks_status(&text),
                    introduction: segment.introduction,
                    text,
                }
            };
            sources.push(page.segments.iter().map(source).collect());
            lines_of_document.extend(lines);
        }
        Self {
            pages: sources,
            dates: DateOrder::of_document(&lines_of_document.join("\n")),
        }
    }
}

/// What the interface learns while the app translates a page.
#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "stage")]
pub enum Progress {
    /// The reader has not chosen a model file yet.
    NoModel,
    LoadingModel,
    ModelFailed {
        problem: ModelProblem,
    },
    Translating,
    /// Only text that passed every check fits here, because nothing else can make a
    /// `VerifiedRewrite`.
    Translated {
        segment: usize,
        #[serde(serialize_with = "as_parts")]
        spanish: VerifiedRewrite,
    },
    /// This segment stays in English.
    KeptOriginal {
        segment: usize,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PartView {
    text: String,
    /// The text is a value in English, copied from the document.
    is_source: bool,
    explanation: Option<String>,
}

fn as_parts<S: Serializer>(rewrite: &VerifiedRewrite, serializer: S) -> Result<S::Ok, S::Error> {
    let view = |part: &Part| match part.clone() {
        Part::Text(text) => PartView {
            text,
            is_source: false,
            explanation: None,
        },
        Part::Value {
            source,
            explanation,
        } => PartView {
            text: source,
            is_source: true,
            explanation,
        },
    };
    serializer.collect_seq(rewrite.parts().iter().map(view))
}

/// What the model made of the parts of a document. A part has nothing if it stays in English.
type Finished = HashMap<Place, Option<VerifiedRewrite>>;

/// The finished parts of one document, on any page. So a page that the reader opens again is there at
/// once.
#[derive(Default)]
struct Session {
    document: u32,
    finished: Finished,
}

impl Session {
    /// Forgets the parts of any other document.
    fn finished_in(&mut self, document: u32) -> &mut Finished {
        if self.document != document {
            *self = Self {
                document,
                finished: Finished::new(),
            };
        }
        &mut self.finished
    }
}

struct LoadedModel {
    model: ModelProcess,
    session: Session,
}

pub struct Translator {
    /// This app. It also runs the model, in a second process.
    program: PathBuf,
    /// The file that remembers the model path between runs.
    settings: Option<PathBuf>,
    model_file: Mutex<Option<PathBuf>>,
    /// Locked during a translation, so that the model works on one page at a time.
    loaded: Mutex<Option<LoadedModel>>,
    /// The channel of the page that the reader is looking at. Every other translation must stop.
    wanted: Mutex<Option<u32>>,
}

impl Translator {
    pub fn new(program: PathBuf, config_folder: Option<PathBuf>) -> Self {
        let settings = config_folder.map(|folder| folder.join("model-path.txt"));
        let remembered = settings
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok());
        Self {
            program,
            settings,
            model_file: Mutex::new(remembered.map(PathBuf::from)),
            loaded: Mutex::default(),
            wanted: Mutex::default(),
        }
    }

    fn use_model_file(&self, path: PathBuf) {
        if let (Some(settings), Some(text)) = (&self.settings, path.to_str()) {
            // If this fails, the app asks for the file again the next time it starts.
            let _ = settings.parent().map(fs::create_dir_all);
            let _ = fs::write(settings, text);
        }
        *self.model_file.lock().unwrap() = Some(path);
    }

    fn start(&self, request: u32) {
        *self.wanted.lock().unwrap() = Some(request);
    }

    /// Ignores a request that a newer one has replaced.
    fn stop(&self, request: u32) {
        let mut wanted = self.wanted.lock().unwrap();
        if *wanted == Some(request) {
            *wanted = None;
        }
    }

    /// Stops the translation and the process with the model. This waits until a translation stops at
    /// its next word.
    pub fn close(&self) {
        *self.wanted.lock().unwrap() = None;
        *self.loaded.lock().unwrap() = None;
    }

    /// Frees the model if its document is not open any more. This waits for the translation to stop,
    /// so it must not run on the main thread.
    fn free_unused_model(&self, documents: &Documents) {
        let mut loaded = self.loaded.lock().unwrap();
        let is_used = |loaded: &LoadedModel| documents.english(loaded.session.document).is_some();
        if !loaded.as_ref().is_some_and(is_used) {
            *loaded = None;
        }
    }

    fn is_wanted(&self, request: u32) -> bool {
        *self.wanted.lock().unwrap() == Some(request)
    }

    /// Takes from seconds to minutes, so it must not run on the main thread.
    fn translate_page(
        &self,
        documents: &Documents,
        document: u32,
        page: usize,
        request: u32,
        send: impl Fn(Progress),
    ) {
        let is_wanted = || self.is_wanted(request) && documents.english(document).is_some();
        // An earlier page may still be finishing its last segment.
        let mut loaded = self.loaded.lock().unwrap();
        if !is_wanted() {
            return;
        }
        let Some(english) = documents.english(document) else {
            return;
        };
        let Some(sources) = english.pages.get(page) else {
            return;
        };
        if loaded.is_none() {
            let Some(file) = self.model_file.lock().unwrap().clone() else {
                return send(Progress::NoModel);
            };
            // Loading takes a while, so a page that stays in English does not need it.
            if sources.iter().any(|source| source.can_translate) {
                send(Progress::LoadingModel);
                match ModelProcess::start(&self.program, &file, is_wanted) {
                    Ok(model) => {
                        *loaded = Some(LoadedModel {
                            model,
                            session: Session::default(),
                        });
                    }
                    Err(error) => {
                        if let Some(problem) = problem(error) {
                            send(Progress::ModelFailed { problem });
                        }
                        return;
                    }
                }
            }
        }
        match &mut *loaded {
            Some(loaded) => {
                let model = &loaded.model;
                let translate = |source: &str| model.translate(source, english.dates, is_wanted);
                let finished = loaded.session.finished_in(document);
                let can_go_on = || is_wanted() && model.is_alive();
                translate_segments(page, sources, finished, can_go_on, translate, &send);
            }
            // Every part of this page stays in English.
            None => {
                let translate = |_: &str| Translation::Original(Reason::NoAnswer);
                let finished = &mut Finished::new();
                translate_segments(page, sources, finished, is_wanted, translate, &send);
            }
        }
        if loaded
            .as_ref()
            .is_some_and(|loaded| !loaded.model.is_alive())
        {
            *loaded = None;
            if is_wanted() {
                let problem = ModelProblem::CannotLoad;
                send(Progress::ModelFailed { problem });
            }
        }
    }
}

/// What to tell the reader. There is nothing to tell if the reader stopped the translation.
fn problem(error: ModelError) -> Option<ModelProblem> {
    match error {
        ModelError::CannotReadFile => Some(ModelProblem::CannotReadFile),
        ModelError::WrongFile => Some(ModelProblem::WrongFile),
        ModelError::CannotLoad => Some(ModelProblem::CannotLoad),
        ModelError::Stopped => None,
    }
}

/// `translate` stands for the model, so that tests can run without one.
///
/// A part can mean something else without the line that introduces it. So it stays in English if the
/// reader did not get that line in Spanish, also when the line is on a page that nobody opened yet.
fn translate_segments(
    page: usize,
    sources: &[Source],
    finished: &mut Finished,
    is_wanted: impl Fn() -> bool,
    translate: impl Fn(&str) -> Translation,
    send: impl Fn(Progress),
) {
    if is_wanted() {
        send(Progress::Translating);
    }
    for (segment, source) in sources.iter().enumerate() {
        if !is_wanted() {
            return;
        }
        let has_context = source
            .introduction
            .is_none_or(|place| matches!(finished.get(&place), Some(Some(_))));
        if !source.can_translate || !has_context {
            send(Progress::KeptOriginal { segment });
            continue;
        }
        let place = Place { page, segment };
        let result = match finished.get(&place) {
            Some(result) => result.clone(),
            None => match translate(&source.text) {
                Translation::Verified(spanish) => Some(spanish),
                Translation::Original(_) => None,
            },
        };
        // The reader may have left the page in the meantime.
        if !is_wanted() {
            return;
        }
        finished.insert(place, result.clone());
        send(match result {
            Some(spanish) => Progress::Translated { segment, spanish },
            None => Progress::KeptOriginal { segment },
        });
    }
}

/// Frees the model in the background if its document is not open any more. A page can load before
/// the app adds the `Translator`.
pub fn free_unused_model(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let translator = app.try_state::<Translator>();
        let documents = app.try_state::<Documents>();
        if let (Some(translator), Some(documents)) = (translator, documents) {
            translator.free_unused_model(&documents);
        }
    });
}

/// Shows the system file picker. Returns false if the user cancels.
#[tauri::command]
pub async fn choose_model(
    window: WebviewWindow,
    translator: State<'_, Translator>,
) -> Result<bool, ()> {
    let file = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter("GGUF", &["gguf"])
        .pick_file()
        .await;
    let Some(file) = file else {
        return Ok(false);
    };
    translator.use_model_file(file.path().to_path_buf());
    Ok(true)
}

/// Starts to translate a page, and stops any earlier translation. The text comes from the open
/// document, not from the interface.
#[tauri::command]
pub fn translate_page(app: AppHandle, document: u32, page: usize, channel: Channel<Progress>) {
    let request = channel.id();
    app.state::<Translator>().start(request);
    tauri::async_runtime::spawn_blocking(move || {
        let translator = app.state::<Translator>();
        let documents = app.state::<Documents>();
        translator.translate_page(&documents, document, page, request, |progress| {
            // This fails only when the window is closing.
            let _ = channel.send(progress);
        });
    });
}

/// `request` is the id of the channel that `translate_page` received.
#[tauri::command]
pub fn stop_translation(translator: State<Translator>, request: u32) {
    translator.stop(request);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::tests::{DOCUMENTS, PROGRAM, build_folder, fixture};
    use locking::{Language, lock};
    use rewriting::Rejection;
    use serde_json::{Value, json};
    use std::cell::{Cell, RefCell};

    /// Checks an answer the way the real crate does, but takes it from the test.
    fn answer(source: &str, spanish: &str) -> Translation {
        let segment = lock(source, Some(DateOrder::MonthFirst)).ok().unwrap();
        match segment.verify(spanish, Language::Spanish) {
            Ok(rewrite) => Translation::Verified(rewrite),
            Err(rejection) => Translation::Original(Reason::Rejected(rejection)),
        }
    }

    fn source(text: &str, can_translate: bool) -> Source {
        Source {
            text: text.to_string(),
            can_translate,
            introduction: None,
        }
    }

    fn json(progress: Progress) -> Value {
        serde_json::to_value(progress).unwrap()
    }

    fn translator_with(name: &str) -> (Translator, PathBuf) {
        let folder = std::env::temp_dir().join(format!("medred-{name}-{}", std::process::id()));
        let translator = Translator::new(build_folder().join(PROGRAM), Some(folder.clone()));
        (translator, folder)
    }

    #[test]
    fn sends_source_values_and_keeps_what_it_cannot_verify() {
        let segments = [
            source("Take 1/2 tablet (12.5 mg) PO BID until 03/16/2026.", true),
            source("Do not take ibuprofen 200 mg.", true),
            source("Glucose 104 H mg/dL 70-99", false),
        ];
        let sent = RefCell::new(Vec::new());
        let fake = |source: &str| match source.starts_with("Take") {
            true => answer(source, "Tome {1} tableta ({2}) {3} hasta el {4}."),
            // This lost its "not".
            false => answer(source, "Tome {1} {2}."),
        };
        let rejected = match fake(&segments[1].text) {
            Translation::Original(reason) => Some(reason),
            Translation::Verified(_) => None,
        };
        assert_eq!(rejected, Some(Reason::Rejected(Rejection::Negation)));
        let send = |progress| sent.borrow_mut().push(json(progress));
        translate_segments(0, &segments, &mut Finished::new(), || true, fake, send);

        let text = |text: &str| json!({ "text": text, "isSource": false, "explanation": null });
        let value = |text: &str, explanation: Option<&str>| json!({ "text": text, "isSource": true, "explanation": explanation });
        let spanish = [
            text("Tome "),
            value("1/2", None),
            text(" tableta ("),
            value("12.5 mg", None),
            text(") "),
            value("PO BID", Some("por la boca, dos veces al día")),
            text(" hasta el "),
            value("03/16/2026", Some("mes/día/año")),
            text("."),
        ];
        let expected = [
            json!({ "stage": "translating" }),
            json!({ "stage": "translated", "segment": 0, "spanish": spanish }),
            json!({ "stage": "keptOriginal", "segment": 1 }),
            json!({ "stage": "keptOriginal", "segment": 2 }),
        ];
        assert_eq!(sent.into_inner(), expected);
    }

    #[test]
    fn sends_nothing_after_the_reader_leaves() {
        let segments = [source("Rest.", true), source("Walk.", true)];
        let (wanted, calls, sent) = (Cell::new(true), Cell::new(0), Cell::new(0));
        let leaves_during_the_first = |source: &str| {
            calls.set(calls.get() + 1);
            wanted.set(false);
            answer(source, "Descanse.")
        };
        let count = |_| sent.set(sent.get() + 1);
        let is_wanted = || wanted.get();
        let finished = &mut Finished::new();
        translate_segments(
            0,
            &segments,
            finished,
            is_wanted,
            leaves_during_the_first,
            count,
        );
        assert_eq!(calls.get(), 1);
        // Only the news that the translation started.
        assert_eq!(sent.get(), 1);
    }

    #[test]
    fn works_only_once_on_each_part_of_a_document() {
        let mut item = source("Take 1 tablet PO BID.", true);
        item.introduction = Some(Place {
            page: 0,
            segment: 0,
        });
        let pages = [
            vec![source("Past illnesses", true), source("Walk.", true)],
            vec![item, source("Do not take ibuprofen 200 mg.", true)],
        ];
        let mut session = Session::default();
        let calls = RefCell::new(Vec::new());
        let mut visit = |document: u32, page: usize, stops_after: usize| {
            calls.borrow_mut().clear();
            let sent = RefCell::new(Vec::new());
            let fake = |source: &str| {
                calls.borrow_mut().push(source.to_string());
                match source {
                    "Past illnesses" => answer(source, "Enfermedades pasadas"),
                    "Walk." => answer(source, "Camine."),
                    "Take 1 tablet PO BID." => answer(source, "Tome {1} tableta {2}."),
                    // This lost its "not".
                    _ => answer(source, "Tome {1} {2}."),
                }
            };
            let is_wanted = || calls.borrow().len() < stops_after;
            let finished = session.finished_in(document);
            let send = |progress| sent.borrow_mut().push(json(progress));
            translate_segments(page, &pages[page], finished, is_wanted, fake, send);
            (sent.into_inner(), calls.borrow().clone())
        };
        let kept = |segment: usize| json!({ "stage": "keptOriginal", "segment": segment });
        let (dose, warning) = ("Take 1 tablet PO BID.", "Do not take ibuprofen 200 mg.");

        // The heading of the first line is on a page that nobody opened yet.
        let (sent, asked) = visit(1, 1, 9);
        assert_eq!(sent[1..], [kept(0), kept(1)]);
        assert_eq!(asked, [warning]);
        // The reader leaves during the second part, so only the first one is done.
        let (_, asked) = visit(1, 0, 2);
        assert_eq!(asked, ["Past illnesses", "Walk."]);
        let (first, asked) = visit(1, 0, 9);
        assert_eq!(asked, ["Walk."]);
        assert_eq!((first.len(), &first[2]["stage"]), (3, &json!("translated")));

        // Now the heading is in Spanish. The rejected part does not get another try.
        let (second, asked) = visit(1, 1, 9);
        assert_eq!(asked, [dose]);
        assert_eq!(second[2], kept(1));
        let values: Vec<_> = second[1]["spanish"].as_array().unwrap().iter().collect();
        assert_eq!(values[1]["text"], "1");
        assert_eq!(values[3]["text"], "PO BID");

        // Nothing is left to do, and the reader gets the same again.
        assert_eq!(visit(1, 0, 9), (first, vec![]));
        assert_eq!(visit(1, 1, 9), (second, vec![]));

        // Another document starts from the beginning, also when the reader comes back.
        for document in [2, 1] {
            let (sent, asked) = visit(document, 1, 9);
            assert_eq!(sent[1..], [kept(0), kept(1)]);
            assert_eq!(asked, [warning]);
        }
    }

    #[test]
    fn a_late_stop_does_not_end_the_next_translation() {
        let (translator, _) = translator_with("stop");
        translator.start(7);
        translator.start(8);
        assert!(!translator.is_wanted(7));
        translator.stop(7);
        assert!(translator.is_wanted(8));
        translator.stop(8);
        assert!(!translator.is_wanted(8));
    }

    #[test]
    fn reports_a_missing_or_wrong_model_only_for_the_open_document() {
        let documents = DOCUMENTS.lock().unwrap();
        let (translator, folder) = translator_with("state");
        let run = |document: u32, request: u32| {
            let sent = RefCell::new(Vec::new());
            let send = |progress| sent.borrow_mut().push(json(progress));
            translator.translate_page(&documents, document, 0, request, send);
            sent.into_inner()
        };
        let first = documents.open_now(&fixture("lab-report.pdf")).unwrap().id;
        translator.start(1);
        assert_eq!(run(first, 1), [json!({ "stage": "noModel" })]);
        // The reader stopped this one.
        assert!(run(first, 2).is_empty());

        translator.use_model_file(fixture("lab-report.txt"));
        let failed = json!({ "stage": "modelFailed", "problem": "wrongFile" });
        let loading = json!({ "stage": "loadingModel" });
        assert_eq!(run(first, 1), [loading, failed]);

        let second = documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap()
            .id;
        assert!(run(first, 1).is_empty());
        documents.close();
        assert!(run(second, 1).is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn remembers_only_the_path_of_the_model() {
        let (translator, folder) = translator_with("settings");
        assert!(translator.model_file.lock().unwrap().is_none());
        let model = PathBuf::from("/models/año nuevo.gguf");
        translator.use_model_file(model.clone());

        let next_run = Translator::new(PathBuf::new(), Some(folder.clone()));
        assert_eq!(*next_run.model_file.lock().unwrap(), Some(model));
        let files: Vec<_> = fs::read_dir(&folder).unwrap().collect();
        let text = fs::read_to_string(files[0].as_ref().unwrap().path()).unwrap();
        fs::remove_dir_all(folder).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(text, "/models/año nuevo.gguf");
    }

    /// The texts of a page that the model may see, or the ones that must stay in the original.
    fn texts(english: &EnglishText, page: usize, can_translate: bool) -> Vec<&str> {
        let sources = english.pages[page].iter();
        sources
            .filter(|source| source.can_translate == can_translate)
            .map(|source| source.text.as_str())
            .collect()
    }

    #[test]
    fn translates_exactly_the_lines_that_the_interface_groups() {
        let documents = DOCUMENTS.lock().unwrap();
        for name in ["discharge-summary.pdf", "lab-report.pdf"] {
            let view = documents.open_now(&fixture(name)).unwrap();
            let english = documents.english(view.id).unwrap();
            // What the interface receives.
            let view = serde_json::to_value(&view).unwrap();
            let pages = view["pages"].as_array().unwrap();
            assert_eq!(pages.len(), english.pages.len());
            for (page, sources) in pages.iter().zip(&english.pages) {
                let text = |line: &Value| -> String {
                    let parts = line.as_array().unwrap().iter();
                    parts.map(|part| part["text"].as_str().unwrap()).collect()
                };
                let lines: Vec<String> =
                    page["lines"].as_array().unwrap().iter().map(text).collect();
                let segments = page["segments"].as_array().unwrap();
                assert_eq!(segments.len(), sources.len());
                let mut next = 0;
                for (segment, source) in segments.iter().zip(sources) {
                    let start = segment["start"].as_u64().unwrap() as usize;
                    let end = segment["end"].as_u64().unwrap() as usize;
                    assert_eq!(start, next);
                    assert_eq!(lines[start..end].join(" "), source.text);
                    next = end;
                }
                assert_eq!(next, lines.len());
            }
        }
    }

    #[test]
    fn chooses_what_to_translate_in_the_test_documents() {
        let documents = DOCUMENTS.lock().unwrap();
        let id = documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap()
            .id;
        let english = documents.english(id).unwrap();
        assert_eq!(english.dates, Some(DateOrder::MonthFirst));
        // One sentence wraps onto a second line.
        let wrapped = "Do not stop taking apixaban unless your doctor tells you to. \
            Stopping it suddenly can raise your risk of a stroke.";
        let (sent, kept) = (texts(&english, 0, true), texts(&english, 0, false));
        assert!(sent.contains(&wrapped));
        // The app cannot tell where two of these rows end, and "AS NEEDED" is not a status.
        assert_eq!((sent.len(), kept.len()), (18, 3));
        let reasons = ["DOB", "/2026", "AS NEEDED: Acetaminophen 500 mg"];
        assert!(
            kept.iter()
                .zip(reasons)
                .all(|(text, reason)| text.contains(reason))
        );
        // Both lists start with "if you have", so all six lines stay in the original.
        let (sent, kept) = (texts(&english, 1, true), texts(&english, 1, false));
        assert_eq!((sent.len(), kept.len()), (4, 6));
        assert_eq!(kept[0], "Call your doctor if you have");

        // The rows and headers of the lab tables stay in the original.
        let id = documents.open_now(&fixture("lab-report.pdf")).unwrap().id;
        let english = documents.english(id).unwrap();
        let kept = texts(&english, 0, false);
        assert_eq!(kept.len(), 21);
        let is_row = |row: &&str| row.contains(char::is_numeric) || row.starts_with("Test Result");
        assert!(kept.iter().all(is_row));

        // A marked and an empty check box.
        let id = documents.open_now(&fixture("form-fields.pdf")).unwrap().id;
        let english = documents.english(id).unwrap();
        let kept = texts(&english, 0, false);
        for item in ["Do not drive for 48 hours.", "Stay in bed for 3 days."] {
            assert!(kept.iter().any(|text| text.contains(item)), "{kept:?}");
        }
    }

    /// Needs the model, which has 5.2 GB, so CI cannot run it. Build the app first:
    ///
    /// cargo build --release
    /// MEDRED_MODEL=<model.gguf> cargo test --release --bin medred-simplified real_model -- --ignored
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs the model file"]
    fn the_real_model_translates_a_page_and_can_start_again() {
        let (translator, folder) = translator_with("real-model");
        translator.use_model_file(std::env::var_os("MEDRED_MODEL").unwrap().into());
        let documents = DOCUMENTS.lock().unwrap();
        let view = documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap();
        let translate = |request, page, after_first: &dyn Fn()| {
            let sent = RefCell::new(Vec::new());
            translator.start(request);
            translator.translate_page(&documents, view.id, page, request, |progress| {
                let progress = json!(progress);
                let is_translated = progress["stage"] == "translated";
                sent.borrow_mut().push(progress);
                if is_translated {
                    after_first();
                }
            });
            sent.into_inner()
        };
        let count = |sent: &[Value], stage| sent.iter().filter(|one| one["stage"] == stage).count();

        // The process with the model dies in the middle of a page.
        let id = std::process::id().to_string();
        let kill = || {
            let mut kill = std::process::Command::new("/usr/bin/pkill");
            kill.args(["-9", "-P", &id, "-f", "--", "--run-model"]);
            assert!(kill.status().unwrap().success());
        };
        let sent = translate(1, 0, &kill);
        assert_eq!(count(&sent, "translated"), 1);
        let failed = json!({ "stage": "modelFailed", "problem": "cannotLoad" });
        assert_eq!(sent.last(), Some(&failed));

        // The next request starts a new one, which stays loaded for the request after it.
        let sent = translate(2, 0, &|| ());
        assert_eq!(count(&sent, "loadingModel"), 1);
        assert_eq!(count(&sent, "modelFailed"), 0);
        assert!(count(&sent, "translated") > 1);
        // The same page again needs no work.
        let start = std::time::Instant::now();
        assert_eq!(translate(3, 0, &|| ()), sent[1..]);
        assert!(start.elapsed().as_millis() < 100);

        // Leaving the page keeps the model, and closing ends the process.
        let sent = translate(4, 1, &|| translator.stop(4));
        assert_eq!(count(&sent, "translated"), 1);
        assert_eq!(count(&sent, "loadingModel"), 0);
        assert!(translator.loaded.lock().unwrap().is_some());
        translator.close();
        let mut search = std::process::Command::new("/usr/bin/pgrep");
        search.args(["-P", &id, "-f", "--", "--run-model"]);
        assert_eq!(search.status().unwrap().code(), Some(1));
        fs::remove_dir_all(folder).unwrap();
    }
}
