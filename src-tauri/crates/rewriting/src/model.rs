//! Runs the language model through llama.cpp. No other file depends on which model it is.

use std::fs::File;
use std::io::Read;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::LazyLock;

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use locking::DateOrder;
use sha2::{Digest, Sha256};

use crate::{Translation, Try, translate};

/// Qwen3.5-4B-Q4_K_M.gguf from huggingface.co/unsloth/Qwen3.5-4B-GGUF. See docs/translation.md.
const MODEL_BYTES: u64 = 2_740_937_888;
const MODEL_SHA256: &str = "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4";

/// The prompt from the translation experiment. Test again after any change.
const INSTRUCTIONS: &str = "You translate hospital papers for a patient who reads Spanish. \
    Write plain Latin American Spanish that someone with little schooling understands, and use 'usted'. \
    Replace medical jargon with everyday words. Keep the full meaning, including every warning and every 'not'. \
    Do not add advice, facts, or comments. Do not leave anything out. \
    Copy numbers and anything in braces, such as {1}, exactly. Output only the Spanish text.";

/// Limits in tokens. A token is a short word or a part of a longer one.
const LONGEST_PROMPT: usize = 1000;
const LONGEST_ANSWER: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelError {
    CannotReadFile,
    /// The file is not the model that this version of the app was tested with.
    WrongFile,
    /// llama.cpp could not load the file. The computer may not have enough free memory.
    CannotLoad,
}

/// llama.cpp starts once and stays ready until the app closes.
static BACKEND: LazyLock<Option<LlamaBackend>> = LazyLock::new(|| {
    let mut backend = LlamaBackend::init().ok()?;
    backend.void_logs();
    Some(backend)
});

/// A loaded model. Dropping it frees the memory.
pub struct Model {
    model: LlamaModel,
    backend: &'static LlamaBackend,
}

impl Model {
    /// Checks the whole file, then loads it. This takes a few seconds.
    ///
    /// The check catches a wrong or damaged file. It cannot stop another program on this computer
    /// from changing the file afterward.
    pub fn load(path: &Path) -> Result<Self, ModelError> {
        check_file(path, MODEL_BYTES, MODEL_SHA256)?;
        let backend = BACKEND.as_ref().ok_or(ModelError::CannotLoad)?;
        Self::start(path, backend, LlamaModelParams::default())
            .or_else(|| {
                // The GPU failed, so use only the processor. An empty list means no GPU.
                let processor = LlamaModelParams::default().with_devices(&[]).ok()?;
                Self::start(path, backend, processor)
            })
            .ok_or(ModelError::CannotLoad)
    }

    /// Also makes a context, because a GPU can have room for the model but not for the work.
    fn start(
        path: &Path,
        backend: &'static LlamaBackend,
        params: LlamaModelParams,
    ) -> Option<Self> {
        let model = LlamaModel::load_from_file(backend, path, &params).ok()?;
        let model = Self { model, backend };
        model.new_context()?;
        Some(model)
    }

    fn new_context(&self) -> Option<LlamaContext<'_>> {
        let size = u32::try_from(LONGEST_PROMPT + LONGEST_ANSWER).ok()?;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(size))
            .with_n_batch(size);
        self.model.new_context(self.backend, params).ok()
    }

    /// Translates one segment into plain Spanish. `dates` comes from `DateOrder::of_document`.
    pub fn translate(&self, source: &str, dates: Option<DateOrder>) -> Translation {
        translate(source, dates, |text, attempt| self.write(text, attempt))
    }

    /// Returns nothing if the text is too long or the model does not finish.
    fn write(&self, text: &str, attempt: Try) -> Option<String> {
        let vocab = self.model.vocab();
        let prompt = self.prompt(text);
        if prompt.len() > LONGEST_PROMPT {
            return None;
        }

        // A new context for each segment, so that nothing carries over from the last one.
        let mut context = self.new_context()?;
        let mut sampler = match attempt {
            Try::First => LlamaSampler::greedy(),
            Try::Second => {
                LlamaSampler::chain_simple([LlamaSampler::temp(0.5), LlamaSampler::dist(1)])
            }
        };

        let mut answer = Vec::new();
        let mut next = prompt;
        for _ in 0..LONGEST_ANSWER {
            context.decode(&mut LlamaBatch::get_one(&next).ok()?).ok()?;
            let token = sampler.sample(&context, -1);
            if vocab.is_eog(token) {
                return String::from_utf8(answer).ok();
            }
            answer.extend(vocab.token_to_piece(token, false, None));
            next = vec![token];
        }
        None
    }

    /// Marks who says what in the format that Qwen expects. The empty "think" part turns off its
    /// long reasoning. Text from the document cannot contain a mark, because it is read as plain
    /// text.
    fn prompt(&self, text: &str) -> Vec<LlamaToken> {
        let vocab = self.model.vocab();
        let marks = |text: &str| vocab.tokenize(text.as_bytes(), false, true);
        let plain = |text: &str| vocab.tokenize(text.as_bytes(), false, false);
        [
            marks("<|im_start|>system\n"),
            plain(INSTRUCTIONS),
            marks("<|im_end|>\n<|im_start|>user\n"),
            plain(text),
            marks("<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"),
        ]
        .concat()
    }
}

fn check_file(path: &Path, bytes: u64, sha256: &str) -> Result<(), ModelError> {
    let mut file = File::open(path).map_err(|_| ModelError::CannotReadFile)?;
    let found = file.metadata().map_err(|_| ModelError::CannotReadFile)?;
    if found.len() != bytes {
        return Err(ModelError::WrongFile);
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hash.update(&buffer[..count]),
            Err(_) => return Err(ModelError::CannotReadFile),
        }
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if found == sha256 {
        Ok(())
    } else {
        Err(ModelError::WrongFile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_exact_file() {
        let path = std::env::temp_dir().join(format!("medred-model-{}", std::process::id()));
        std::fs::write(&path, "abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let results = [
            check_file(&path, 3, abc),
            check_file(&path, 4, abc),
            check_file(&path, 3, MODEL_SHA256),
            Model::load(&path).map(|_| ()),
        ];
        std::fs::remove_file(&path).unwrap();
        let wrong = Err(ModelError::WrongFile);
        assert_eq!(results, [Ok(()), wrong, wrong, wrong]);
        let missing = check_file(&path, 3, abc);
        assert_eq!(missing, Err(ModelError::CannotReadFile));
    }

    #[test]
    fn starts_llama_cpp() {
        assert!(BACKEND.is_some());
    }
}
