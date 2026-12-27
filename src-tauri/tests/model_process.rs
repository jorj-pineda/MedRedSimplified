//! Starts the real app program as the process that runs the language model.

use std::path::{Path, PathBuf};
use std::process::Command;

use rewriting::{DateOrder, Translation, Try, translate};
use worker::model::{LIMITS, ModelWorker, ModelWorkerError};

fn start(model: &Path) -> Result<ModelWorker, ModelWorkerError> {
    let program = Path::new(env!("CARGO_BIN_EXE_medred-simplified"));
    #[cfg(windows)]
    {
        let _ = worker::let_worker_run(program);
        let _ = worker::let_worker_read(model);
    }
    let mut command = Command::new(program);
    command.arg("--run-model").arg(model);
    ModelWorker::start(command, LIMITS, || true)
}

#[test]
fn the_app_program_refuses_a_file_that_is_not_the_model() {
    // On Windows, `start` changes the permissions of this file, so it must not be a shared one.
    let file = std::env::temp_dir().join(format!("medred-wrong-model-{}", std::process::id()));
    assert_eq!(start(&file).err(), Some(ModelWorkerError::CannotLoad(0)));
    std::fs::write(&file, "Not a model").unwrap();
    let wrong = start(&file).err();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(wrong, Some(ModelWorkerError::CannotLoad(1)));
}

/// Needs the model, which has 5.2 GB, so CI cannot run it:
///
/// MEDRED_MODEL=<model.gguf> cargo test --release --test model_process -- --ignored
#[test]
#[ignore = "needs the model file"]
fn the_app_program_translates_in_a_sandbox() {
    let model = PathBuf::from(std::env::var_os("MEDRED_MODEL").unwrap());
    // This fails unless the system confirms the sandbox.
    let mut worker = start(&model).unwrap();
    let mut translate = |source: &str| {
        let dates = Some(DateOrder::MonthFirst);
        let write = |text: &str, attempt| {
            let answer = worker.write(text, attempt == Try::Second, || true);
            answer.unwrap()
        };
        match translate(source, dates, || true, write) {
            Translation::Verified(rewrite) => rewrite.text(),
            Translation::Original(reason) => panic!("{reason:?}"),
        }
    };
    let spanish = translate("Do not take ibuprofen 200 mg.");
    assert!(spanish.starts_with("No tome ibuprofen 200 mg"), "{spanish}");
    let spanish = translate("Take 1 tablet PO BID until 03/16/2026.");
    assert!(spanish.contains("dos veces al día"), "{spanish}");
}
