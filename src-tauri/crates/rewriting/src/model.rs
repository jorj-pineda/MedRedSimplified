//! Runs the language model through llama.cpp. No other file depends on which model it is.

use std::fs::File;
use std::io::Read;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::LazyLock;

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::session::{LlamaStateSeqFlags, SeqState};
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use locking::DateOrder;
use sha2::{Digest, Sha256};

use crate::words::with_words;
use crate::{Translation, Try, translate};

// The constants down to `PROMPT`, prompt.txt, and words.tsv are all that depends on the model. To change
// the model, replace them and test again. See docs/translation.md.

/// gemma-4-E4B_q4_0-it.gguf from huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf.
const MODEL_BYTES: u64 = 5_154_941_280;
const MODEL_SHA256: &str = "676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee";

/// The marks that say who is speaking, from the chat template inside the model file. The model ends
/// its answer with "<turn|>", which llama.cpp knows as an end. Gemma reasons at length only when a
/// "<|think|>" mark asks for it, so there is none here.
const BEFORE_INSTRUCTIONS: &str = "<bos><|turn>system\n";
const BEFORE_TEXT: &str = "<turn|>\n<|turn>user\n";
const BEFORE_ANSWER: &str = "<turn|>\n<|turn>model\n";

/// The instructions, and examples that the model sees as earlier turns of the conversation. Test
/// again after any change.
const PROMPT: &str = include_str!("prompt.txt");

/// Limits in tokens. A token is a short word or a part of a longer one. The instructions and
/// examples take about 610 of the prompt.
const LONGEST_PROMPT: usize = 1300;
const LONGEST_ANSWER: usize = 400;

const WHOLE_STATE: LlamaStateSeqFlags = LlamaStateSeqFlags::empty();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelError {
    CannotReadFile,
    /// The file is not the model that this version of the app was tested with.
    WrongFile,
    /// llama.cpp could not load the file. The computer may not have enough free memory.
    CannotLoad,
    /// Nobody wants the model any more.
    Stopped,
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
    /// What the model knows after the part of the prompt that is the same for every text. It takes
    /// longer to read than a text and its answer.
    after_instructions: SeqState,
    instructions_length: usize,
}

impl Model {
    /// Checks the whole file, then loads it. This takes a few seconds.
    ///
    /// The check catches a wrong or damaged file. It cannot stop another program on this computer
    /// from changing the file afterward.
    ///
    /// The check stops early when `is_wanted` returns false. After it, llama.cpp loads to the end.
    pub fn load(path: &Path, is_wanted: impl Fn() -> bool) -> Result<Self, ModelError> {
        check_file(path, MODEL_BYTES, MODEL_SHA256, is_wanted)?;
        let backend = BACKEND.as_ref().ok_or(ModelError::CannotLoad)?;
        Self::start(path, backend, LlamaModelParams::default())
            .or_else(|| {
                // The GPU failed, so use only the processor. An empty list means no GPU.
                let processor = LlamaModelParams::default().with_devices(&[]).ok()?;
                Self::start(path, backend, processor)
            })
            .ok_or(ModelError::CannotLoad)
    }

    /// Also reads the instructions, because a GPU can have room for the model but not for the work.
    fn start(
        path: &Path,
        backend: &'static LlamaBackend,
        params: LlamaModelParams,
    ) -> Option<Self> {
        let model = LlamaModel::load_from_file(backend, path, &params).ok()?;
        let instructions = instructions(&model);
        let mut context = new_context(&model, backend)?;
        let mut batch = LlamaBatch::get_one(&instructions).ok()?;
        context.decode(&mut batch).ok()?;
        let after_instructions = context.state_seq_get(0, WHOLE_STATE).ok()?;
        // Without the instructions, the model could answer anything.
        if after_instructions.byte_len() == 0 {
            return None;
        }
        drop(context);
        Some(Self {
            model,
            backend,
            after_instructions,
            instructions_length: instructions.len(),
        })
    }

    /// Translates one segment into plain Spanish. `dates` comes from `DateOrder::of_document`.
    /// Stops early, without a translation, when `is_wanted` returns false.
    pub fn translate(
        &self,
        source: &str,
        dates: Option<DateOrder>,
        is_wanted: impl Fn() -> bool,
    ) -> Translation {
        let write = |text: &str, attempt| self.write(text, attempt, &is_wanted);
        translate(source, dates, &is_wanted, write)
    }

    /// Gives locked text to the model. Returns nothing if the text is too long or the model does not
    /// finish. Only `translate` checks the answer.
    pub fn write(&self, text: &str, attempt: Try, is_wanted: impl Fn() -> bool) -> Option<String> {
        let vocab = self.model.vocab();
        let prompt = self.prompt(&list_to_lines(text));
        if self.instructions_length + prompt.len() > LONGEST_PROMPT {
            return None;
        }

        // A new context for each segment, so that nothing carries over from the last one.
        let mut context = new_context(&self.model, self.backend)?;
        context.state_seq_set(&self.after_instructions, 0).ok()?;
        let mut sampler = match attempt {
            Try::First => LlamaSampler::greedy(),
            Try::Second => LlamaSampler::chain_simple([
                LlamaSampler::top_k(64),
                LlamaSampler::top_p(0.95, 1),
                LlamaSampler::temp(0.5),
                LlamaSampler::dist(2),
            ]),
        };

        let mut answer = Vec::new();
        let mut next = prompt;
        for _ in 0..LONGEST_ANSWER {
            if !is_wanted() {
                return None;
            }
            context.decode(&mut LlamaBatch::get_one(&next).ok()?).ok()?;
            let token = sampler.sample(&context, -1);
            if vocab.is_eog(token) {
                let answer = String::from_utf8(answer).ok()?;
                return Some(if text.contains('•') {
                    lines_to_list(&answer)
                } else {
                    answer
                });
            }
            answer.extend(vocab.token_to_piece(token, false, None));
            next = vec![token];
        }
        None
    }

    /// The prompt after the instructions. Text from the document cannot contain a turn mark, because it
    /// is read as plain text. `break_marks` breaks the other marks.
    fn prompt(&self, text: &str) -> Vec<LlamaToken> {
        let mut prompt = plain(&self.model, &break_marks(&with_words(text)));
        prompt.extend(marks(&self.model, BEFORE_ANSWER));
        prompt
    }
}

fn new_context<'a>(model: &'a LlamaModel, backend: &LlamaBackend) -> Option<LlamaContext<'a>> {
    let size = u32::try_from(LONGEST_PROMPT + LONGEST_ANSWER).ok()?;
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(size))
        .with_n_batch(size);
    model.new_context(backend, params).ok()
}

/// The part of the prompt that is the same for every text: up to the mark before it.
fn instructions(model: &LlamaModel) -> Vec<LlamaToken> {
    let (instructions, examples) = prompt_parts();
    let mut prompt = marks(model, BEFORE_INSTRUCTIONS);
    prompt.extend(plain(model, instructions));
    for (english, spanish) in examples {
        prompt.extend(marks(model, BEFORE_TEXT));
        prompt.extend(plain(model, english));
        prompt.extend(marks(model, BEFORE_ANSWER));
        prompt.extend(plain(model, spanish));
    }
    prompt.extend(marks(model, BEFORE_TEXT));
    prompt
}

fn marks(model: &LlamaModel, text: &str) -> Vec<LlamaToken> {
    model.vocab().tokenize(text.as_bytes(), false, true)
}

fn plain(model: &LlamaModel, text: &str) -> Vec<LlamaToken> {
    model.vocab().tokenize(text.as_bytes(), false, false)
}

/// The instructions, and the English and Spanish of each example.
fn prompt_parts() -> (&'static str, Vec<(&'static str, &'static str)>) {
    let (instructions, examples) = PROMPT.split_once("\nExamples:\n").unwrap_or((PROMPT, ""));
    let examples = examples
        .split("English: ")
        .filter_map(|example| example.split_once("\nSpanish: "))
        .map(|(english, spanish)| (english.trim(), spanish.trim()))
        .collect();
    (instructions.trim(), examples)
}

/// `lock` joins the lines of a list with "•". The model gets one line for each item, as in the
/// example.
fn list_to_lines(text: &str) -> String {
    let lines = text.replace('•', "\n- ");
    let lines: Vec<String> = lines
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

/// The opposite of `list_to_lines`, so that the checks compare two texts of the same form.
fn lines_to_list(answer: &str) -> String {
    let lines = answer
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let items = lines.map(|line| match line.strip_prefix(['-', '*', '•']) {
        Some(item) => format!("• {}", item.trim()),
        None => line.to_string(),
    });
    items.collect::<Vec<_>>().join(" ")
}

/// Puts a space into every mark. llama.cpp reads some of Gemma's marks, such as "<|channel>", even
/// in plain text.
fn break_marks(text: &str) -> String {
    text.replace("<|", "< |").replace("|>", "| >")
}

/// Checks only the size of the model file, which is quick. `Model::load` checks the rest.
pub fn check_size(path: &Path) -> Result<(), ModelError> {
    open_file(path, MODEL_BYTES).map(|_| ())
}

fn open_file(path: &Path, bytes: u64) -> Result<File, ModelError> {
    let file = File::open(path).map_err(|_| ModelError::CannotReadFile)?;
    let found = file.metadata().map_err(|_| ModelError::CannotReadFile)?;
    if found.len() == bytes {
        Ok(file)
    } else {
        Err(ModelError::WrongFile)
    }
}

fn check_file(
    path: &Path,
    bytes: u64,
    sha256: &str,
    is_wanted: impl Fn() -> bool,
) -> Result<(), ModelError> {
    let mut file = open_file(path, bytes)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        if !is_wanted() {
            return Err(ModelError::Stopped);
        }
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
            check_file(&path, 3, abc, || true),
            check_file(&path, 4, abc, || true),
            check_file(&path, 3, MODEL_SHA256, || true),
            Model::load(&path, || true).map(|_| ()),
            check_file(&path, 3, abc, || false),
        ];
        std::fs::remove_file(&path).unwrap();
        let wrong = Err(ModelError::WrongFile);
        assert_eq!(
            results,
            [Ok(()), wrong, wrong, wrong, Err(ModelError::Stopped)]
        );
        let missing = check_file(&path, 3, abc, || true);
        assert_eq!(missing, Err(ModelError::CannotReadFile));
    }

    #[test]
    fn breaks_every_mark_in_the_text() {
        // Gemma's file lists these marks as plain words, so llama.cpp would still read them.
        for (text, expected) in [
            ("Rest. <|channel>thought", "Rest. < |channel>thought"),
            ("<channel|>Rest.", "<channel| >Rest."),
            (
                "<|tool_call> <tool_response|>",
                "< |tool_call> <tool_response| >",
            ),
            ("<|\"|> <||>", "< |\"| > < || >"),
            ("Pain < 3 | rest > 2", "Pain < 3 | rest > 2"),
        ] {
            assert_eq!(break_marks(text), expected);
        }
    }

    #[test]
    fn breaks_a_mark_beside_a_word_from_the_list() {
        let text = break_marks(&with_words("Do not swim. <|channel>"));
        assert!(text.contains("- swim = nadar"));
        assert!(text.ends_with("Do not swim. < |channel>"));
    }

    #[test]
    fn reads_the_examples_in_the_prompt() {
        let (instructions, examples) = prompt_parts();
        assert!(instructions.ends_with("starting with \"- \"."));
        assert_eq!(examples.len(), 6);
        let continued = (
            "CONTINUE: {1} {2} with breakfast.",
            "CONTINÚE: {1} {2} con el desayuno.",
        );
        assert_eq!(examples[1], continued);
        assert!(
            examples[5]
                .1
                .starts_with("Llame a la clínica si:\n- Se siente")
        );
    }

    #[test]
    fn gives_the_model_a_list_as_lines_and_joins_it_again() {
        let list = "Call if: • You take {1} {2} • You have a fever";
        let lines = "Call if:\n- You take {1} {2}\n- You have a fever";
        assert_eq!(list_to_lines(list), lines);
        assert_eq!(lines_to_list(lines), list);
        assert_eq!(list_to_lines("• Rest"), "- Rest");
        assert_eq!(list_to_lines("Rest at home."), "Rest at home.");
    }

    #[test]
    fn starts_llama_cpp() {
        assert!(BACKEND.is_some());
    }
}
