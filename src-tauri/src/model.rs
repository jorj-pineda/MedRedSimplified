//! Runs the language model in a second process of this app, which has no access to the user's files
//! or the network once the model is loaded. The `worker` crate holds the details.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use rewriting::{DateOrder, Model, ModelError, Translation, Try, check_size, translate};
use worker::model::{LIMITS, ModelWorker, ModelWorkerError, serve};

/// The first argument of the second process. The path of the model file follows it.
const RUN_MODEL: &str = "--run-model";

/// The number of each error in the messages between the two processes.
const ERRORS: [ModelError; 3] = [
    ModelError::CannotReadFile,
    ModelError::WrongFile,
    ModelError::CannotLoad,
];

/// Answers the app until it closes the pipe, if this process is the second one. This must come
/// before anything else in `main`.
pub fn serve_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == RUN_MODEL) {
        let file = arguments.next().unwrap_or_default();
        let served = serve(|| load(&file), write);
        std::process::exit(i32::from(served.is_err()));
    }
}

/// The app kills this process if nobody wants the model any more.
fn load(file: &OsStr) -> Result<Model, u8> {
    let number = |error| ERRORS.iter().position(|known| *known == error);
    Model::load(Path::new(file), || true).map_err(|error| number(error).unwrap_or(2) as u8)
}

fn write(
    model: &Model,
    text: &str,
    second_try: bool,
    is_wanted: &dyn Fn() -> bool,
) -> Option<String> {
    let attempt = if second_try { Try::Second } else { Try::First };
    model.write(text, attempt, is_wanted)
}

/// A process with a loaded model. Dropping it stops the process.
pub struct ModelProcess(RefCell<ModelWorker>);

impl ModelProcess {
    /// Never loads the model in this process instead.
    pub fn start(
        program: &Path,
        file: &Path,
        is_wanted: impl Fn() -> bool + Sync,
    ) -> Result<Self, ModelError> {
        // The reader may have chosen a private file by mistake. Its permissions must not change.
        check_size(file)?;
        // On Windows, the sandbox applies before the process reads its own program or the model.
        #[cfg(windows)]
        {
            // If one of these fails and the process needed it, the start fails too.
            let _ = worker::let_worker_run(program);
            let _ = worker::let_worker_read(file);
        }
        let mut command = Command::new(program);
        command.arg(RUN_MODEL).arg(file);
        match ModelWorker::start(command, LIMITS, is_wanted) {
            Ok(worker) => Ok(Self(RefCell::new(worker))),
            Err(ModelWorkerError::NotWanted) => Err(ModelError::Stopped),
            Err(ModelWorkerError::CannotLoad(reason)) => Err(ERRORS
                .get(usize::from(reason))
                .copied()
                .unwrap_or(ModelError::CannotLoad)),
            Err(ModelWorkerError::Worker(_)) => Err(ModelError::CannotLoad),
        }
    }

    /// Locks the values and checks the answer in this process. After an error, every text stays in
    /// the original.
    pub fn translate(
        &self,
        source: &str,
        dates: Option<DateOrder>,
        is_wanted: impl Fn() -> bool + Sync,
    ) -> Translation {
        translate(source, dates, &is_wanted, |text, attempt| {
            let mut worker = self.0.borrow_mut();
            let is_second = attempt == Try::Second;
            worker.write(text, is_second, &is_wanted).ok().flatten()
        })
    }

    pub fn is_alive(&self) -> bool {
        self.0.borrow().is_alive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::tests::fixture;

    /// The program does not exist, so another error would mean that the app went on with this file.
    #[test]
    fn leaves_a_wrong_file_alone() {
        let start = |name| ModelProcess::start(Path::new("no-program"), &fixture(name), || true);
        let wrong = start("discharge-summary.pdf").err();
        assert_eq!(wrong, Some(ModelError::WrongFile));
        let missing = start("no-such-file.gguf").err();
        assert_eq!(missing, Some(ModelError::CannotReadFile));
    }
}
