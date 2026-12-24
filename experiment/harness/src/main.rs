//! Prototype. Runs one model with one prompt over a list of segments through the app's `lock` and
//! `verify`. The two tries, the limits, and the context match `src-tauri/crates/rewriting`.
//!
//! harness translate <model.gguf> <prompt.txt> <segments.txt> <out.jsonl> [--cpu] [--seed N]
//! harness check     <model.gguf> <prompt.txt> <pairs.jsonl>  <out.jsonl>
//! harness lock      <segments.txt>
//!
//! A line of segments.txt is "kind, tab, text". A line without a tab is an ordinary segment.
//! A line of pairs.jsonl has "id", "masked" (English), and "raw" (Spanish), with placeholders.

use std::fs;
use std::io::Write;
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;
use locking::{Language, lock};
use serde_json::{Value, json};

const LONGEST_PROMPT: usize = 1000;
const LONGEST_ANSWER: usize = 400;

struct Runner {
    backend: LlamaBackend,
    model: LlamaModel,
    instructions: String,
    is_gemma: bool,
}

impl Runner {
    fn load(path: &str, prompt: &str, cpu: bool) -> Self {
        let mut backend = LlamaBackend::init().unwrap();
        backend.void_logs();
        let mut params = LlamaModelParams::default();
        if cpu {
            params = params.with_devices(&[]).unwrap();
        }
        let model = LlamaModel::load_from_file(&backend, Path::new(path), &params).unwrap();
        let runner = Self {
            backend,
            model,
            instructions: fs::read_to_string(prompt).unwrap().trim().to_string(),
            is_gemma: path.to_lowercase().contains("gemma"),
        };
        runner.context();
        runner
    }

    fn context(&self) -> llama_cpp_2::context::LlamaContext<'_> {
        let size = (LONGEST_PROMPT + LONGEST_ANSWER) as u32;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(size))
            .with_n_batch(size);
        self.model.new_context(&self.backend, params).unwrap()
    }

    /// Greedy without a seed, and temperature 0.5 with one.
    fn write(&self, text: &str, seed: Option<u32>) -> Option<String> {
        let vocab = self.model.vocab();
        let marks = |text: &str| vocab.tokenize(text.as_bytes(), false, true);
        let plain = |text: &str| vocab.tokenize(text.as_bytes(), false, false);
        let (system, user, answer) = if self.is_gemma {
            ("<bos><|turn>system\n", "<turn|>\n<|turn>user\n", "<turn|>\n<|turn>model\n")
        } else {
            (
                "<|im_start|>system\n",
                "<|im_end|>\n<|im_start|>user\n",
                "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
            )
        };
        let prompt = [marks(system), plain(&self.instructions), marks(user), plain(text), marks(answer)].concat();
        if prompt.len() > LONGEST_PROMPT {
            eprintln!("prompt too long: {} tokens", prompt.len());
            return None;
        }
        let mut context = self.context();
        let mut sampler = match seed {
            None => LlamaSampler::greedy(),
            Some(seed) => LlamaSampler::chain_simple([LlamaSampler::temp(0.5), LlamaSampler::dist(seed)]),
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
}

/// `lock` joins lines, so a list travels as one line with bullets. The model sees real lines.
fn to_lines(text: &str) -> String {
    text.replace(" • ", "\n- ")
}

fn to_one_line(text: &str) -> String {
    let lines = text.trim().lines().map(str::trim).filter(|line| !line.is_empty());
    let lines = lines.map(|line| match line.strip_prefix(['-', '*', '•']) {
        Some(item) => format!("• {}", item.trim()),
        None => line.to_string(),
    });
    lines.collect::<Vec<_>>().join(" ")
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| arguments.iter().position(|argument| argument == name);
    if arguments[0] == "lock" {
        for (index, _, source) in segments(&arguments[1]) {
            match lock(&source, None) {
                Ok(segment) => println!("{index}\tok\t{}", segment.text_for_model()),
                Err(reason) => println!("{index}\t{reason:?}\t{source}"),
            }
        }
        return;
    }
    let seed = flag("--seed").map_or(1, |index| arguments[index + 1].parse().unwrap());
    let start = Instant::now();
    let runner = Runner::load(&arguments[1], &arguments[2], flag("--cpu").is_some());
    let load = start.elapsed().as_secs_f32();
    let mut out = fs::File::create(&arguments[4]).unwrap();
    writeln!(out, "{}", json!({"load_seconds": load, "seed": seed})).unwrap();

    if arguments[0] == "check" {
        for line in fs::read_to_string(&arguments[3]).unwrap().lines() {
            let pair: Value = serde_json::from_str(line).unwrap();
            let text = |key: &str| to_lines(pair[key].as_str().unwrap());
            let start = Instant::now();
            let answer = runner.write(&format!("English: {}\n\nSpanish: {}", text("masked"), text("raw")), None);
            let row = json!({"id": pair["id"], "answer": answer, "seconds": start.elapsed().as_secs_f32()});
            writeln!(out, "{row}").unwrap();
        }
        return;
    }
    for (id, kind, source) in segments(&arguments[3]) {
        let mut row = json!({"id": id, "kind": kind, "source": source});
        match lock(&source, None) {
            Err(reason) => row["result"] = json!(format!("NotSent({reason:?})")),
            Ok(segment) => {
                row["masked"] = json!(segment.text_for_model());
                let start = Instant::now();
                let mut tries = Vec::new();
                for seed in [None, Some(seed)] {
                    let answer = runner.write(&to_lines(segment.text_for_model()), seed);
                    let Some(answer) = answer else {
                        tries.push(json!({"raw": null, "verdict": "NoAnswer"}));
                        continue;
                    };
                    let answer = to_one_line(&answer);
                    match segment.verify(&answer, Language::Spanish) {
                        Ok(rewrite) => {
                            row["spanish"] = json!(rewrite.text());
                            tries.push(json!({"raw": answer, "verdict": "Accepted"}));
                            break;
                        }
                        Err(reason) => tries.push(json!({"raw": answer, "verdict": format!("{reason:?}")})),
                    }
                }
                row["seconds"] = json!(start.elapsed().as_secs_f32());
                row["result"] = tries.last().unwrap()["verdict"].clone();
                row["tries"] = json!(tries);
            }
        }
        writeln!(out, "{row}").unwrap();
    }
}

fn segments(path: &str) -> Vec<(usize, String, String)> {
    let text = fs::read_to_string(path).unwrap();
    let lines = text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with('#'));
    let parts = lines.map(|line| line.split_once('\t').unwrap_or(("ordinary", line)));
    parts.enumerate().map(|(i, (kind, text))| (i + 1, kind.to_string(), text.trim().to_string())).collect()
}
