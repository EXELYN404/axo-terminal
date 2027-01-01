//! In-process inference for GGUF models.
//!
//! The weights are read straight from the GGUF file by candle, quantisation
//! included, so there is no `llama.cpp`, no server process and no C compiler on
//! the path between `axo` and the model. The tokenizer is rebuilt from the
//! GGUF metadata for the same reason: one file download, nothing else to fetch.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use anyhow::{anyhow, Context, Result};
use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::generation::LogitsProcessor;
use candle_transformers::models::quantized_qwen2::ModelWeights;
use tokenizers::models::bpe::BPE;
use tokenizers::pre_tokenizers::byte_level::ByteLevel;
use tokenizers::pre_tokenizers::sequence::Sequence as PreSequence;
use tokenizers::pre_tokenizers::split::{Split, SplitPattern};
use tokenizers::{SplitDelimiterBehavior, Tokenizer};

use crate::download;

/// ChatML as Qwen2.5 and the Dolphin fine-tunes of it expect it.
/// Pre-tokenisation as declared by Qwen2.5's `tokenizer.json`.
const QWEN_SPLIT: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";

pub const IM_START: &str = "<|im_start|>";
pub const IM_END: &str = "<|im_end|>";

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub stopped_at_limit: bool,
}

#[derive(Debug, Clone)]
pub struct GenerateOptions {
    pub max_tokens: usize,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub seed: u64,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            max_tokens: 512,
            temperature: Some(0.7),
            top_p: Some(0.95),
            seed: 42,
        }
    }
}

pub struct Model {
    weights: ModelWeights,
    tokenizer: Tokenizer,
    device: Device,
    im_start: u32,
    im_end: u32,
    eos: Vec<u32>,
    context: usize,
    pub id: String,
}

impl Model {
    /// Loads a GGUF file, taking the tokenizer from the same metadata block.
    pub fn load(path: &Path, id: impl Into<String>) -> Result<Self> {
        let mut file =
            File::open(path).with_context(|| format!("membuka model {}", path.display()))?;
        let content = gguf_file::Content::read(&mut file).context("membaca header GGUF")?;

        let tokenizer = tokenizer_from_metadata(&content.metadata)
            .context("membangun tokenizer dari metadata GGUF")?;
        let context = content
            .metadata
            .get("qwen2.context_length")
            .and_then(|value| value.to_u32().ok())
            .unwrap_or(32768) as usize;

        let im_start = tokenizer
            .token_to_id(IM_START)
            .ok_or_else(|| anyhow!("{IM_START} tidak ada di kosakata model"))?;
        let im_end = tokenizer
            .token_to_id(IM_END)
            .ok_or_else(|| anyhow!("{IM_END} tidak ada di kosakata model"))?;

        let mut eos = vec![im_end];
        if let Some(id) = content
            .metadata
            .get("tokenizer.ggml.eos_token_id")
            .and_then(|value| value.to_u32().ok())
        {
            if id != im_end {
                eos.push(id);
            }
        }

        let device = Device::Cpu;
        let weights =
            ModelWeights::from_gguf(content, &mut file, &device).context("memuat bobot GGUF")?;

        Ok(Self {
            weights,
            tokenizer,
            device,
            im_start,
            im_end,
            eos,
            context,
            id: id.into(),
        })
    }

    pub fn context_length(&self) -> usize {
        self.context
    }

    /// Generates a reply, calling `on_delta` with each new piece of text as it
    /// becomes decodable. `cancelled` is polled between tokens so the UI's stop
    /// key reaches a running generation.
    pub fn generate(
        &mut self,
        messages: &[ChatMessage],
        options: &GenerateOptions,
        mut on_delta: impl FnMut(&str),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Stats> {
        let mut tokens = self.encode_prompt(messages)?;

        let stats = Stats {
            prompt_tokens: tokens.len(),
            ..Stats::default()
        };
        if tokens.is_empty() {
            return Err(anyhow!("prompt kosong setelah tokenisasi"));
        }

        let mut sampler = LogitsProcessor::new(options.seed, options.temperature, options.top_p);
        let mut offset = 0usize;
        let mut produced = Vec::new();
        let mut sent = 0usize;
        let mut stats = stats;

        for _ in 0..options.max_tokens {
            if cancelled() {
                break;
            }

            let input = Tensor::new(&tokens[offset..], &self.device)?.unsqueeze(0)?;
            // `forward` already selects the last position, so this is (vocab,).
            let logits = self.weights.forward(&input, offset)?.squeeze(0)?;
            let next = sampler.sample(&logits)?;

            offset = tokens.len();
            tokens.push(next);
            stats.completion_tokens += 1;

            if self.eos.contains(&next) {
                break;
            }

            produced.push(next);
            let text = self
                .tokenizer
                .decode(&produced, true)
                .map_err(|err| anyhow!("dekode token: {err}"))?;
            if text.len() > sent {
                on_delta(&text[sent..]);
                sent = text.len();
            }

            if tokens.len() >= self.context {
                stats.stopped_at_limit = true;
                break;
            }
        }

        Ok(stats)
    }

    /// Token ids for a piece of text, using the rebuilt tokenizer.
    pub fn encode_text(&self, text: &str) -> Result<Vec<u32>> {
        Ok(self
            .tokenizer
            .encode(text, false)
            .map_err(|err| anyhow!("tokenisasi: {err}"))?
            .get_ids()
            .to_vec())
    }

    /// The prompt as token ids. The ChatML markers are inserted as their own
    /// vocabulary ids: a byte-level BPE would otherwise split `<|im_start|>`
    /// into pieces and the model would never see a real turn boundary.
    pub fn encode_prompt(&self, messages: &[ChatMessage]) -> Result<Vec<u32>> {
        let mut ids = Vec::new();
        for message in messages {
            ids.push(self.im_start);
            ids.extend(self.encode_text(&message.role)?);
            ids.extend(self.encode_text("\n")?);
            ids.extend(self.encode_text(message.content.trim_end())?);
            ids.push(self.im_end);
            ids.extend(self.encode_text("\n")?);
        }
        ids.push(self.im_start);
        ids.extend(self.encode_text("assistant\n")?);
        Ok(ids)
    }

    /// ChatML as text, for logs and tests.
    pub fn render(&self, messages: &[ChatMessage]) -> String {
        let mut out = String::new();
        for message in messages {
            out.push_str(IM_START);
            out.push_str(&message.role);
            out.push('\n');
            out.push_str(message.content.trim_end());
            out.push_str(IM_END);
            out.push('\n');
        }
        out.push_str(IM_START);
        out.push_str("assistant\n");
        out
    }

    pub fn im_start(&self) -> u32 {
        self.im_start
    }

    pub fn im_end(&self) -> u32 {
        self.im_end
    }
}

/// Rebuilds a GPT-2 style BPE tokenizer from GGUF metadata. Qwen2.5 ships
/// `tokenizer.ggml.model = "gpt2"`: a token list, merges, and byte-level
/// pre-tokenisation, which is exactly what `tokenizers` wants.
fn tokenizer_from_metadata(metadata: &HashMap<String, gguf_file::Value>) -> Result<Tokenizer> {
    let tokens = metadata
        .get("tokenizer.ggml.tokens")
        .ok_or_else(|| anyhow!("metadata tokenizer.ggml.tokens hilang"))?
        .to_vec()?;

    let mut vocab: ahash::AHashMap<String, u32> = ahash::AHashMap::with_capacity(tokens.len());
    for (index, value) in tokens.iter().enumerate() {
        vocab.insert(value.to_string()?.clone(), index as u32);
    }

    let merges_value = metadata
        .get("tokenizer.ggml.merges")
        .ok_or_else(|| anyhow!("metadata tokenizer.ggml.merges hilang"))?
        .to_vec()?;
    let mut merges: Vec<(String, String)> = Vec::with_capacity(merges_value.len());
    for value in merges_value {
        let pair = value.to_string()?;
        let (left, right) = pair
            .split_once(' ')
            .ok_or_else(|| anyhow!("merge tidak berbentuk 'kiri kanan': {pair}"))?;
        merges.push((left.to_string(), right.to_string()));
    }

    let bpe = BPE::builder()
        .vocab_and_merges(vocab, merges)
        .build()
        .map_err(|err| anyhow!("BPE: {err}"))?;

    // The same two-step split Qwen2.5 declares in `tokenizer.json`. ByteLevel's
    // own regex differs on punctuation ("llama.cpp") and on digits
    // ("\p{N}" here, "\p{N}{1,3}" there), which is enough to change ids.
    let split = Split::new(
        SplitPattern::Regex(QWEN_SPLIT.into()),
        SplitDelimiterBehavior::Isolated,
        false,
    )
    .map_err(|err| anyhow!("regex split: {err}"))?;
    let byte_level = ByteLevel::new(false, false, false);

    let mut tokenizer = Tokenizer::new(bpe);
    tokenizer.with_pre_tokenizer(Some(PreSequence::new(vec![
        split.into(),
        byte_level.into(),
    ])));
    tokenizer.with_decoder(Some(tokenizers::decoders::byte_level::ByteLevel::default()));
    Ok(tokenizer)
}

/// Where a catalogue entry keeps its weights.
pub fn weights_path(home: &Path, entry_id: &str, file: &str) -> std::path::PathBuf {
    home.join("models").join(entry_id).join(file)
}

/// Downloads the weights when they are not on disk yet, printing progress to
/// the terminal. Returns the path either way.
pub async fn ensure_weights(
    home: &Path,
    entry_id: &str,
    repo: &str,
    file: &str,
) -> Result<std::path::PathBuf> {
    let dest = weights_path(home, entry_id, file);
    if dest.exists() {
        return Ok(dest);
    }
    download::pull(repo, file, &dest).await?;
    Ok(dest)
}
